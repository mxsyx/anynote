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
    fn new(notebook: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let denied = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (d, s, r) = (denied.clone(), stop.clone(), requests.clone());
        let device = id();
        let generation = id();
        let lineage = id();
        let worker = std::thread::spawn(move || {
            let mut manifests = BTreeMap::<String, Value>::new();
            let mut committed = std::collections::BTreeSet::<String>::new();
            let mut objects = BTreeMap::<String, Vec<u8>>::new();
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
                let method = line.split_whitespace().next().unwrap_or("");
                let segments = path.split('/').collect::<Vec<_>>();
                let body_start = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                if method == "GET" && segments.get(4) == Some(&"objects") {
                    let body = &objects[segments[5]];
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .unwrap();
                    stream.write_all(body).unwrap();
                    continue;
                }
                let (value, status) = if d.load(Ordering::SeqCst) {
                    (json!({"error":{"code":"FORBIDDEN"}}), "403 Forbidden")
                } else if path == "/v1/capabilities" {
                    (
                        json!({"protocolVersion":1,"schemaVersions":[5],"capabilities":["d1-records-v1","conditional-head","backup-discovery-v1","backup-sets-v1","writer-takeover","capture-v1","retention-gc","maintenance-lifecycle-v1","transfer-resume-v1"]}),
                        "200 OK",
                    )
                } else if path == "/v1/captures/pending-acks" {
                    (json!([]), "200 OK")
                } else if path.ends_with("/backup/plan") {
                    let manifest = Manifest::parse(&bytes[body_start..]).unwrap();
                    let value: Value = serde_json::from_slice(manifest.bytes()).unwrap();
                    let missing = manifest.objects().keys().cloned().collect::<Vec<_>>();
                    manifests.insert(value["generationId"].as_str().unwrap().into(), value);
                    (json!({"missing": missing}), "200 OK")
                } else if method == "PUT" && segments.get(6) == Some(&"objects") {
                    objects.insert(segments[7].into(), bytes[body_start..].to_vec());
                    (json!({"ok":true}), "200 OK")
                } else if path.ends_with("/commit") {
                    committed.insert(segments[5].into());
                    (json!({"ok":true}), "200 OK")
                } else if path.ends_with("/manifest") {
                    (manifests[segments[5]].clone(), "200 OK")
                } else if segments.get(4) == Some(&"backup") {
                    if let Some(manifest) = manifests.get(segments[5]) {
                        (
                            json!({"id":segments[5], "snapshotSeq":manifest["snapshotSeq"], "status":if committed.contains(segments[5]) { "committed" } else { "staging" }}),
                            "200 OK",
                        )
                    } else {
                        (json!({"error":{"code":"NOT_FOUND"}}), "404 Not Found")
                    }
                } else if path.starts_with("/v1/backups") && !committed.is_empty() {
                    let backups = committed.iter().map(|id| {
                        let m = &manifests[id];
                        json!({"id":id,"notebookId":m["notebookId"],"lineageId":m["lineageId"],"name":m["notebookName"],"createdAt":m["createdAt"],"snapshotSeq":m["snapshotSeq"],"databaseBytes":m["database"]["size"],"backupSet":m["backupSet"]})
                    }).collect::<Vec<_>>();
                    let offset = path
                        .split("cursor=")
                        .nth(1)
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0);
                    let next = (offset + 1 < backups.len()).then(|| (offset + 1).to_string());
                    (
                        json!({"backups":backups.into_iter().skip(offset).take(1).collect::<Vec<_>>(),"warnings":[],"cursor":next}),
                        "200 OK",
                    )
                } else if path.starts_with("/v1/backups") {
                    (
                        json!({"backups":[{"id":generation,"notebookId":notebook,"lineageId":lineage,"name":"Remote book","createdAt":"2026-11-10T00:00:00Z","snapshotSeq":1,"databaseBytes":4096,"backupSet":{"id":generation,"createdAt":"2026-11-10T00:00:00Z","notebooks":[notebook]}}],"warnings":[],"cursor":null}),
                        "200 OK",
                    )
                } else if path == "/v1/devices" {
                    (
                        json!([{"id":device,"notebookId":notebook,"lineageId":lineage,"expiresAt":2000000000000u64,"revoked":0}]),
                        "200 OK",
                    )
                } else if path.starts_with("/v1/devices/") {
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
fn cloud_adapter_discovers_without_local_source_and_rechecks_device_permissions() {
    let f = Fixture::new();
    let server = Server::new(id());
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
        Operation::Discover {
            connection: connection.clone(),
            cursor: None,
        },
        false,
    );
    assert_eq!(o.status(), TaskStatus::Completed, "{:?}", o.report());
    assert_eq!(o.report().backups().len(), 1);
    let backup = &o.report().backups()[0];
    assert_eq!(backup.name(), "手动备份");
    assert_eq!(backup.bytes(), Some(4096));
    assert!(
        matches!(backup.restore(), Operation::CloudRestoreBatch { connection: id, destination, .. } if id == &connection && destination.as_os_str().is_empty())
    );

    let o = f.run(
        Operation::Devices {
            connection: connection.clone(),
        },
        false,
    );
    assert_eq!(o.status(), TaskStatus::Completed);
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
        Operation::BackupCloudAll { connection },
        false,
        &cancel,
        &f.vault,
        &|_| {},
    );
    assert_eq!(o.status(), TaskStatus::Cancelled);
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
fn cloud_manual_backup_covers_all_books_and_restores_a_committed_version() {
    let f = Fixture::new();
    let server = Server::new(id());
    let connection = id();
    {
        let state = RuntimeState::open(&f.root.path().join("management")).unwrap();
        save_recovery_connection(
            &state,
            &f.vault,
            RecoveryConnection {
                id: connection.clone(),
                name: "Cloud".into(),
                endpoint: server.endpoint.clone(),
                allow_insecure: true,
            },
            "fixture-token",
        )
        .unwrap();
    }
    let added = f
        .queue
        .submit(|catalog| {
            let id = catalog.create_notebook("Added later")?.id;
            catalog
                .notebook(&id)?
                .create_node(&CreateNode::note("Note", "Content to restore"), &[])?;
            Ok(id)
        })
        .unwrap()
        .wait()
        .unwrap();
    let progress = RefCell::new(Vec::new());
    let result = execute(
        f.root.path(),
        &f.queue,
        Operation::BackupCloudAll {
            connection: connection.clone(),
        },
        false,
        &Default::default(),
        &f.vault,
        &|report| progress.borrow_mut().push(report),
    );
    assert_eq!(
        result.status(),
        TaskStatus::Completed,
        "{:?}",
        result.report()
    );
    assert_eq!(result.report().lines().len(), 2);
    assert!(
        progress
            .borrow()
            .iter()
            .any(|r| r.progress() == Some((1, 2)))
    );
    let versions = f.run(
        Operation::Discover {
            connection: connection.clone(),
            cursor: None,
        },
        false,
    );
    assert_eq!(
        versions.report().backups().len(),
        1,
        "{:?}",
        versions.report()
    );
    f.queue
        .submit(move |catalog| {
            catalog.notebook(&added)?.create_node(
                &CreateNode::note("Later", "Must not appear in the first batch"),
                &[],
            )?;
            Ok(())
        })
        .unwrap()
        .wait()
        .unwrap();
    let cancel = ManagementCancellation::default();
    let interrupted = execute(
        f.root.path(),
        &f.queue,
        Operation::BackupCloudAll {
            connection: connection.clone(),
        },
        false,
        &cancel,
        &f.vault,
        &|report| {
            if report.progress() == Some((1, 2)) {
                cancel.cancel();
            }
        },
    );
    assert_eq!(
        interrupted.status(),
        TaskStatus::Cancelled,
        "{:?}",
        interrupted.report()
    );
    let incomplete = f.run(
        Operation::Discover {
            connection: connection.clone(),
            cursor: None,
        },
        false,
    );
    assert_eq!(incomplete.report().backups().len(), 2);
    let partial = incomplete
        .report()
        .backups()
        .iter()
        .find(|b| b.status() == TaskStatus::Interrupted)
        .unwrap();
    assert_eq!(
        f.run(partial.restore().clone(), true).status(),
        TaskStatus::Failed
    );
    assert_eq!(
        f.run(
            Operation::BackupCloudAll {
                connection: connection.clone()
            },
            false
        )
        .status(),
        TaskStatus::Completed
    );
    let history = f.run(
        Operation::Discover {
            connection,
            cursor: None,
        },
        false,
    );
    assert_eq!(history.report().backups().len(), 3);
    assert_eq!(
        history
            .report()
            .backups()
            .iter()
            .filter(|b| b.status() == TaskStatus::Completed)
            .count(),
        2
    );
    let destination = f.root.path().join("restored");
    std::fs::create_dir(&destination).unwrap();
    let mut operation = versions
        .report()
        .backups()
        .iter()
        .find(|b| b.notebooks() == 2)
        .unwrap()
        .restore()
        .clone();
    if let Operation::CloudRestoreBatch {
        destination: path, ..
    } = &mut operation
    {
        *path = destination.clone();
    }
    let restored = f.run(operation, true);
    assert_eq!(
        restored.status(),
        TaskStatus::Completed,
        "{:?}",
        restored.report()
    );
    let books = f
        .queue
        .submit(|catalog| catalog.catalog_entries())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(books.len(), 4);
    let paths = std::fs::read_dir(destination)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);
    drop(f.queue);
    let mut names = vec![];
    for path in paths {
        let book = ReadonlyNotebook::open(&path, None).unwrap();
        book.integrity_check().unwrap();
        if book.metadata().name == "Added later（导入）" {
            assert_eq!(book.nodes().unwrap().len(), 1);
        }
        names.push(book.metadata().name.clone());
    }
    assert!(names.contains(&"Added later（导入）".into()));
    assert!(names.contains(&"Cloud book（导入）".into()));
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
