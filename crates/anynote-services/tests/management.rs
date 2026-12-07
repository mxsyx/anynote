use anynote_core::{backend::*, management::*};
use anynote_services::{
    cloud::*,
    credentials::{Result as SecretResult, SecretStore},
    management::{ManagementCancellation, Outcome, execute},
};
use anynote_storage::{notebook::*, runtime_state::RuntimeState};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use zeroize::Zeroizing;

#[test]
fn display_times_use_utc_plus_eight() {
    use anynote_services::management::{backup_date, sync_time};

    for (input, expected) in [
        ("2026-12-07T02:03:04.567Z", "2026-12-07 10:03:04 UTC+8"),
        ("2026-12-31T20:30:00Z", "2027-01-01 04:30:00 UTC+8"),
        ("2024-02-28T20:30:00Z", "2024-02-29 04:30:00 UTC+8"),
        ("2026-12-07T10:03:04+08:00", "2026-12-07 10:03:04 UTC+8"),
        ("2026-12-07T02:03:04-05:00", "2026-12-07 15:03:04 UTC+8"),
    ] {
        let timestamp = chrono::DateTime::parse_from_rfc3339(input)
            .unwrap()
            .timestamp_millis() as u64;
        assert_eq!(backup_date(input), expected);
        assert_eq!(sync_time(timestamp), expected);
    }
    assert_eq!(sync_time(0), "1970-01-01 08:00:00 UTC+8");
    assert_eq!(sync_time(u64::MAX), "");
    assert_eq!(backup_date("unknown"), "unknown");
    assert_eq!(backup_date(""), "");
}

#[derive(Default)]
struct Vault(RefCell<BTreeMap<String, Vec<u8>>>);
impl SecretStore for Vault {
    fn read(&self, id: &str) -> SecretResult<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.borrow().get(id).cloned().map(Zeroizing::new))
    }
    fn write(&self, id: &str, bytes: &[u8]) -> SecretResult<()> {
        self.0.borrow_mut().insert(id.into(), bytes.to_vec());
        Ok(())
    }
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
struct Fixture {
    root: tempfile::TempDir,
    queue: WriteQueue,
    vault: Vault,
    notebook: String,
}
impl Fixture {
    fn new() -> Self {
        let tmp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/tests/services/management");
        std::fs::create_dir_all(&tmp).unwrap();
        let root = tempfile::tempdir_in(tmp.canonicalize().unwrap()).unwrap();
        std::fs::create_dir(root.path().join("workspace")).unwrap();
        let queue = WriteQueue::open(&root.path().join("workspace"), 4).unwrap();
        let notebook = queue
            .submit(|s| Ok(s.create_notebook("Cloud book")?.id))
            .unwrap()
            .wait()
            .unwrap();
        Self {
            root,
            queue,
            vault: Vault::default(),
            notebook,
        }
    }
    fn run(&self, op: Operation, confirmed: bool) -> Outcome {
        execute(
            self.root.path(),
            &self.queue,
            op,
            confirmed,
            &Default::default(),
            &self.vault,
            &|_| {},
        )
    }
}
struct Server {
    endpoint: String,
    denied: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let denied = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (d, s, r) = (denied.clone(), stop.clone(), requests.clone());
        let mut devices = json!([
            {"id":id(),"expiresAt":2000000000000u64,"revoked":0},
            {"id":id(),"expiresAt":2000000000000u64,"revoked":0},
            {"id":id(),"expiresAt":2000000000000u64,"revoked":1}
        ]);
        let worker = std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0u8; 4096];
                let mut length = None;
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..end]);
                        let content = header
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|s| s.parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        length = Some(end + 4 + content);
                    }
                    if length.is_some_and(|n| bytes.len() >= n) {
                        break;
                    }
                }
                if bytes.is_empty() {
                    continue;
                }
                let raw = String::from_utf8_lossy(&bytes);
                let line = raw.lines().next().unwrap_or("").to_owned();
                r.lock().unwrap().push(line.clone());
                let path = line.split_whitespace().nth(1).unwrap_or("");
                let (value, status) = if d.load(Ordering::SeqCst) {
                    (json!({"error":{"code":"FORBIDDEN"}}), "403 Forbidden")
                } else if path == "/v1/capabilities" {
                    (
                        json!({"protocolVersion":1,"schemaVersions":[5],"capabilities":["d1-records-v1","record-sync-v1","capture-v1","transfer-resume-v1"]}),
                        "200 OK",
                    )
                } else if path == "/v1/pairings" {
                    (
                        json!({"code":"a".repeat(64),"expiresAt":2000000000000u64}),
                        "200 OK",
                    )
                } else if path == "/v1/devices" {
                    (devices.clone(), "200 OK")
                } else if let Some(id) = path.strip_prefix("/v1/devices/") {
                    assert!(line.starts_with("DELETE "));
                    for device in devices.as_array_mut().unwrap() {
                        if device["id"] == id {
                            device["revoked"] = json!(1);
                        }
                    }
                    (json!({"ok":true}), "200 OK")
                } else {
                    (json!({"error":{"code":"UNKNOWN"}}), "404 Not Found")
                };
                let body = serde_json::to_vec(&value).unwrap();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        Self {
            endpoint,
            denied,
            stop,
            requests,
            worker: Some(worker),
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.worker.take().unwrap().join().unwrap();
    }
}
#[test]
fn cloud_adapter_rechecks_device_permissions() {
    let f = Fixture::new();
    let server = Server::new();
    let connection = id();
    {
        let state = RuntimeState::open(&f.root.path().join("management")).unwrap();
        save_recovery_connection(
            &state,
            &f.vault,
            RecoveryConnection {
                id: connection.clone(),
                name: "Fixture".into(),
                endpoint: server.endpoint.clone(),
                allow_insecure: true,
            },
            "fixture-token",
        )
        .unwrap();
    }
    let o = f.run(
        Operation::Devices {
            connection: connection.clone(),
        },
        false,
    );
    assert_eq!(o.status(), TaskStatus::Completed);
    assert_eq!(
        o.report().lines()[0].1,
        anynote_core::tr!(
            "management.capture.device_expires",
            "2033-05-18 11:33:20 UTC+8"
        )
    );
    assert!(
        !o.report().lines()[0]
            .1
            .contains(anynote_core::tr!("management.available"))
    );
    assert_eq!(o.report().lines().len(), 2);
    assert_eq!(o.report().actions().len(), 2);
    let selected = o.report().lines()[0].0.clone();
    let remaining = o.report().lines()[1].0.clone();
    let revoke = o.report().actions()[0].operation().clone();
    let rejected = f.run(revoke.clone(), false);
    assert_eq!(rejected.status(), TaskStatus::Failed);
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.starts_with("DELETE"))
    );
    server.denied.store(true, Ordering::SeqCst);
    let denied = f.run(revoke.clone(), true);
    assert_eq!(denied.status(), TaskStatus::Failed);
    assert!(denied.report().summary().contains("权限"));
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.starts_with("DELETE"))
    );
    server.denied.store(false, Ordering::SeqCst);
    let done = f.run(revoke, true);
    assert_eq!(done.status(), TaskStatus::Completed);
    assert_eq!(done.report().lines().len(), 1);
    assert_eq!(done.report().lines()[0].0, remaining);
    assert_eq!(done.report().actions().len(), 1);
    let deletes: Vec<_> = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.starts_with("DELETE "))
        .cloned()
        .collect();
    assert_eq!(
        deletes,
        vec![format!("DELETE /v1/devices/{selected} HTTP/1.1")]
    );
    let refreshed = f.run(
        Operation::Devices {
            connection: connection.clone(),
        },
        false,
    );
    assert_eq!(refreshed.report().lines(), done.report().lines());
    let last = f.run(done.report().actions()[0].operation().clone(), true);
    assert_eq!(last.status(), TaskStatus::Completed);
    assert!(last.report().lines().is_empty());
    assert!(last.report().actions().is_empty());
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.starts_with("DELETE"))
    );
    let cancel = ManagementCancellation::default();
    cancel.cancel();
    let o = execute(
        f.root.path(),
        &f.queue,
        Operation::SyncCloudAll { connection },
        false,
        &cancel,
        &f.vault,
        &|_| {},
    );
    assert_eq!(o.status(), TaskStatus::Cancelled);
}

#[test]
fn pairing_result_is_available_in_session_but_not_persisted() {
    let f = Fixture::new();
    let server = Server::new();
    let connection = id();
    let state = RuntimeState::open(&f.root.path().join("management")).unwrap();
    save_recovery_connection(
        &state,
        &f.vault,
        RecoveryConnection {
            id: connection.clone(),
            name: "Fixture".into(),
            endpoint: server.endpoint.clone(),
            allow_insecure: true,
        },
        "fixture-token",
    )
    .unwrap();
    drop(state);
    let operation = Operation::PairDevice { connection };
    let outcome = f.run(operation.clone(), false);
    assert_eq!(
        outcome.status(),
        TaskStatus::Completed,
        "{}",
        outcome.report().summary()
    );
    assert_eq!(outcome.report().lines()[0].1, "a".repeat(64));
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.starts_with("POST /v1/pairings "))
    );
    let mut job = JobDetails::new(
        TaskRecord::new(uuid::Uuid::new_v4(), RecoveryPolicy::ReadOnly),
        &operation,
    );
    job.progress(outcome.report().clone());
    assert!(job.operation().is_none());
    assert!(job.persisted(false).report().lines().is_empty());
}
#[test]
fn group_cancellation_preserves_committed_book_and_reports_unstarted_books() {
    {
        let f = Fixture::new();
        let second = f
            .queue
            .submit(|s| Ok(s.create_notebook("Second")?.id))
            .unwrap()
            .wait()
            .unwrap();
        let disk = f.root.path().join("disk");
        std::fs::create_dir(&disk).unwrap();
        let added = f.run(Operation::ConfigureLocal { directory: disk }, false);
        assert_eq!(
            added.status(),
            TaskStatus::Completed,
            "{:?}",
            added.report()
        );
        let overview = f.run(Operation::Overview, false);
        let target = overview
            .report()
            .choices()
            .iter()
            .find(|c| *c.kind() == ChoiceKind::LocalTarget)
            .unwrap()
            .id()
            .to_owned();
        let operation = Operation::LocalBackup {
            target: target.clone(),
        };
        let cancel = ManagementCancellation::default();
        let outcome = execute(
            f.root.path(),
            &f.queue,
            operation,
            false,
            &cancel,
            &f.vault,
            &|report| {
                if report.summary() == "备份已提交" {
                    cancel.cancel();
                }
            },
        );
        assert_eq!(
            outcome.status(),
            TaskStatus::Cancelled,
            "{:?}",
            outcome.report()
        );
        let committed = outcome
            .report()
            .lines()
            .iter()
            .find(|(_, value)| value.contains("已提交"))
            .unwrap()
            .0
            .clone();
        let (committed_id, unstarted_id, unstarted_name) = if committed == "Cloud book" {
            (f.notebook.clone(), second.clone(), "Second")
        } else {
            (second.clone(), f.notebook.clone(), "Cloud book")
        };
        assert!(
            outcome
                .report()
                .lines()
                .iter()
                .any(|(id, value)| id == unstarted_name && value == "未执行（已取消）")
        );
        let overview = f.run(Operation::Overview, false);
        let root = anynote_services::local_backup::initialize_target(
            f.root.path().join("disk").as_path(),
            &[],
            &anynote_services::local_backup::NativeVolumes,
        )
        .unwrap();
        let batches = anynote_services::local_backup::list_batches(
            &root,
            &anynote_services::local_backup::NativeVolumes,
        )
        .unwrap();
        assert_eq!(batches.len(), 1);
        let members = anynote_services::local_backup::list_backups(
            &batches[0].target(&root).unwrap(),
            &anynote_services::local_backup::NativeVolumes,
        )
        .unwrap();
        assert!(members.iter().any(|(id, _, _)| id == &committed_id));
        assert!(!members.iter().any(|(id, _, _)| id == &unstarted_id));
        assert_eq!(overview.report().choices().len(), 1);
        let contents = f.run(Operation::LocalContents { target, offset: 0 }, false);
        assert_eq!(
            contents.report().backups()[0].status(),
            TaskStatus::Interrupted
        );
        let restore = contents.report().backups()[0].restore().clone();
        assert_eq!(f.run(restore, true).status(), TaskStatus::Failed);
    }
}
#[test]
fn sensitive_jobs_are_not_persisted_and_restore_replay_is_not_offered() {
    let task = TaskRecord::new(uuid::Uuid::new_v4(), RecoveryPolicy::ReadOnly);
    let mut job = JobDetails::new(
        task.clone(),
        &Operation::SaveConnection {
            name: "secret".into(),
            endpoint: "https://example.invalid".into(),
            token: "do-not-store".into(),
        },
    );
    job.progress(Report::new("do-not-store"));
    let json = serde_json::to_string(&job.persisted(false)).unwrap();
    assert!(!json.contains("do-not-store"));
    let mut task = task;
    task.transition(TaskStatus::Interrupted).unwrap();
    let restore = JobDetails::new(
        task,
        &Operation::LocalRestore {
            target: id(),
            notebook: id(),
            destination: PathBuf::from("/tmp"),
        },
    );
    assert!(!restore.can_retry());
    let _: Value = serde_json::from_str(&json).unwrap();
}

#[test]
fn manual_backup_includes_new_notebooks_and_replaces_the_single_directory() {
    let f = Fixture::new();
    let first = f.root.path().join("first");
    let second = f.root.path().join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    assert_eq!(
        f.run(
            Operation::ConfigureLocal {
                directory: first.clone()
            },
            false
        )
        .status(),
        TaskStatus::Completed
    );
    let added_later = f
        .queue
        .submit(|catalog| {
            let id = catalog.create_notebook("Added after configuration")?.id;
            catalog
                .notebook(&id)?
                .create_node(&CreateNode::note("New content", "Keep this content"), &[])?;
            Ok(id)
        })
        .unwrap()
        .wait()
        .unwrap();
    let target = |f: &Fixture| {
        f.run(Operation::Overview, false)
            .report()
            .choices()
            .iter()
            .find(|c| *c.kind() == ChoiceKind::LocalTarget)
            .unwrap()
            .id()
            .to_owned()
    };
    let first_id = target(&f);
    let result = f.run(
        Operation::LocalBackup {
            target: first_id.clone(),
        },
        false,
    );
    assert_eq!(
        result.status(),
        TaskStatus::Completed,
        "{:?}",
        result.report()
    );
    let root = anynote_services::local_backup::initialize_target(
        &first,
        &[],
        &anynote_services::local_backup::NativeVolumes,
    )
    .unwrap();
    let batches = anynote_services::local_backup::list_batches(
        &root,
        &anynote_services::local_backup::NativeVolumes,
    )
    .unwrap();
    let members = anynote_services::local_backup::list_backups(
        &batches[0].target(&root).unwrap(),
        &anynote_services::local_backup::NativeVolumes,
    )
    .unwrap();
    assert_eq!(members.len(), 2);
    assert!(members.iter().any(|(id, _, _)| id == &added_later));
    assert_eq!(
        f.run(Operation::ConfigureLocal { directory: second }, false)
            .status(),
        TaskStatus::Completed
    );
    let overview = f.run(Operation::Overview, false);
    assert_eq!(
        overview
            .report()
            .choices()
            .iter()
            .filter(|c| *c.kind() == ChoiceKind::LocalTarget)
            .count(),
        1
    );
    assert_ne!(target(&f), first_id);
    assert_eq!(
        f.run(Operation::ConfigureLocal { directory: first }, false)
            .status(),
        TaskStatus::Completed
    );
    let contents = f.run(
        Operation::LocalContents {
            target: first_id,
            offset: 0,
        },
        false,
    );
    assert_eq!(contents.status(), TaskStatus::Completed);
    assert_eq!(contents.report().backups().len(), 1);
    assert_eq!(contents.report().backups()[0].notebooks(), 2);
}

#[test]
fn local_history_restores_the_whole_selected_batch_and_preserves_older_content() {
    let f = Fixture::new();
    f.queue
        .submit(|catalog| {
            let second = catalog.create_notebook("Second")?.id;
            catalog
                .notebook(&second)?
                .create_node(&CreateNode::note("Original", "First batch"), &[])?;
            Ok(())
        })
        .unwrap()
        .wait()
        .unwrap();
    let disk = f.root.path().join("batch-disk");
    std::fs::create_dir(&disk).unwrap();
    assert_eq!(
        f.run(Operation::ConfigureLocal { directory: disk }, false)
            .status(),
        TaskStatus::Completed
    );
    let target = f.run(Operation::Overview, false).report().choices()[0]
        .id()
        .to_owned();
    assert_eq!(
        f.run(
            Operation::LocalBackup {
                target: target.clone()
            },
            false
        )
        .status(),
        TaskStatus::Completed
    );
    let first = f.run(
        Operation::LocalContents {
            target: target.clone(),
            offset: 0,
        },
        false,
    );
    assert_eq!(first.report().backups().len(), 1);
    assert_eq!(first.report().backups()[0].notebooks(), 2);
    let source = f.notebook.clone();
    f.queue
        .submit(move |catalog| {
            catalog
                .notebook(&source)?
                .create_node(&CreateNode::note("Later", "Second batch only"), &[])?;
            catalog.create_notebook("Third")?;
            Ok(())
        })
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        f.run(
            Operation::LocalBackup {
                target: target.clone()
            },
            false
        )
        .status(),
        TaskStatus::Completed
    );
    let history = f.run(Operation::LocalContents { target, offset: 0 }, false);
    assert_eq!(history.report().backups().len(), 2);
    assert_eq!(history.report().backups()[0].notebooks(), 3);
    let destination = f.root.path().join("batch-restore");
    std::fs::create_dir(&destination).unwrap();
    let mut restore = first.report().backups()[0].restore().clone();
    let Operation::LocalRestoreBatch {
        destination: path, ..
    } = &mut restore
    else {
        panic!("batch restore")
    };
    *path = destination.clone();
    let result = f.run(restore, true);
    assert_eq!(
        result.status(),
        TaskStatus::Completed,
        "{:?}",
        result.report()
    );
    assert_eq!(
        f.queue
            .submit(|catalog| catalog.catalog_entries())
            .unwrap()
            .wait()
            .unwrap()
            .len(),
        5
    );
    drop(f.queue);
    let paths = std::fs::read_dir(destination)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);
    for path in paths {
        let restored = ReadonlyNotebook::open(&path, None).unwrap();
        restored.integrity_check().unwrap();
        if restored.metadata().name == "Cloud book（导入）" {
            assert!(restored.nodes().unwrap().is_empty());
        } else {
            assert_eq!(restored.metadata().name, "Second（导入）");
            assert_eq!(restored.nodes().unwrap().len(), 1);
        }
    }
}
