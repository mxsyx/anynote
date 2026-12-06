use anynote_services::{
    cloud::*,
    config_migration::{Result as SecretResult, credentials::SecretStore},
};
use anynote_storage::{notebook::*, runtime_state::RuntimeState};
use serde_json::json;
use std::{cell::RefCell, collections::BTreeMap, fs, path::Path};
use zeroize::Zeroizing;
fn temp() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/rm10");
    fs::create_dir_all(&root).unwrap();
    tempfile::tempdir_in(root.canonicalize().unwrap()).unwrap()
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn connection() -> RecoveryConnection {
    RecoveryConnection {
        id: id(),
        name: "Recovery".into(),
        endpoint: "https://backup.example".into(),
        allow_insecure: false,
    }
}
fn identity(c: &RecoveryConnection, upload: bool) -> TransferIdentity {
    TransferIdentity {
        connection_id: c.id.clone(),
        endpoint: c.endpoint.clone(),
        notebook_id: id(),
        lineage_id: id(),
        direction: if upload {
            Direction::Upload
        } else {
            Direction::Download
        },
        writer: upload.then(|| WriterIdentity {
            device_id: id(),
            epoch: 1,
        }),
    }
}
#[test]
fn javascript_manifest_numbers_order_and_protocol_bounds() {
    let value =
        serde_json::from_str(r#"{"10":10,"2":2,"z":-0.0,"a":1e-7,"01":0.000001,"𐀀":"中\n\""}"#)
            .unwrap();
    assert_eq!(
        stringify(&value).unwrap(),
        "{\"2\":2,\"10\":10,\"z\":0,\"a\":1e-7,\"01\":0.000001,\"𐀀\":\"中\\n\\\"\"}"
    );
    assert!(stringify(&json!(9007199254740992u64)).is_err());
    assert_eq!(
        stringify(&json!(9007199254740991u64)).unwrap(),
        "9007199254740991"
    );
    let mut v: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/rust-migration/corpus/cloud-snapshot.json"
    ))
    .unwrap();
    v["generationId"] = json!(id());
    v["lineageId"] = json!(id());
    v["deviceId"] = json!(id());
    v["expectedHead"] = json!("");
    v["writerEpoch"] = json!(1);
    let valid = Manifest::parse(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(valid.bytes(), stringify(&v).unwrap().as_bytes());
    for (key, value) in [
        ("writerEpoch", json!(0)),
        ("snapshotSeq", json!(9007199254740992u64)),
        ("snapshotSeq", json!(1.5)),
        ("protocolVersion", json!(2)),
        ("expectedHead", json!("bad")),
    ] {
        let mut bad = v.clone();
        bad[key] = value;
        assert!(
            Manifest::parse(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{key}"
        );
    }
    let mut bad = v.clone();
    bad["database"]["chunks"][0]["size"] = json!(1);
    assert!(Manifest::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad = v.clone();
    bad["assets"][0]["path"] = json!("../escape");
    assert!(Manifest::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut repeated = v.clone();
    let chunk = json!({"sha256":"a".repeat(64),"size":CHUNK_BYTES});
    repeated["database"] = json!({"chunkSize":CHUNK_BYTES,"size":CHUNK_BYTES*2,"sha256":"b".repeat(64),"chunks":[chunk.clone(),chunk]});
    assert_eq!(
        Manifest::parse(&serde_json::to_vec(&repeated).unwrap())
            .unwrap()
            .data()
            .database
            .chunks
            .len(),
        2
    );
}
#[test]
fn connection_secret_separation_and_retry_after() {
    #[derive(Default)]
    struct Vault(RefCell<BTreeMap<String, Vec<u8>>>);
    impl SecretStore for Vault {
        fn read(&self, id: &str) -> SecretResult<Option<Zeroizing<Vec<u8>>>> {
            Ok(self.0.borrow().get(id).cloned().map(Zeroizing::new))
        }
        fn write(&self, id: &str, value: &[u8]) -> SecretResult<()> {
            self.0.borrow_mut().insert(id.into(), value.into());
            Ok(())
        }
    }
    let temp = temp();
    let state = RuntimeState::open(temp.path()).unwrap();
    let vault = Vault::default();
    let c = connection();
    save_recovery_connection(&state, &vault, c.clone(), "NEVER_PERSIST_THIS_TOKEN").unwrap();
    assert!(CloudClient::from_vault(c.clone(), &vault).is_ok());
    assert_eq!(recovery_connections(&state).unwrap(), vec![c.clone()]);
    save_recovery_connection(&state, &vault, c.clone(), "changed").unwrap();
    assert_eq!(recovery_connections(&state).unwrap(), vec![c]);
    drop(state);
    for entry in fs::read_dir(temp.path()).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(24).any(|b| b == b"NEVER_PERSIST_THIS_TOKEN"));
    }
    for endpoint in [
        "http://example.com",
        "https://u:p@example.com",
        "https://example.com/?secret=x",
        "file:///tmp",
    ] {
        let mut c = connection();
        c.endpoint = endpoint.into();
        assert!(c.validate().is_err());
    }
    assert_eq!(retry_after("120", 0), Some(120000));
    assert_eq!(
        retry_after("999999999999999999999999999", 0),
        Some(86400000)
    );
    assert_eq!(
        retry_after("Thu, 01 Jan 1970 00:00:02 GMT", 1000),
        Some(1000)
    );
    assert_eq!(retry_after("invalid", 0), None);
}
#[test]
fn durable_snapshot_pending_exclusive_lease_and_identity() {
    let temp = temp();
    let data = temp.path().join("data");
    fs::create_dir(&data).unwrap();
    let state = temp.path().join("state");
    fs::create_dir(&state).unwrap();
    let queue = WriteQueue::open(&data, 2).unwrap();
    let notebook = queue
        .submit(|s| Ok(s.create_notebook("cloud")?.id))
        .unwrap()
        .wait()
        .unwrap();
    let name = notebook.clone();
    let root = data.clone();
    let mut cut = queue
        .submit(move |s| s.capture_snapshot(&name, &root, &Cancellation::default()))
        .unwrap()
        .wait()
        .unwrap();
    let c = connection();
    let i = identity(&c, true);
    let mut session = TransferSession::open(&state, i.clone()).unwrap();
    assert!(TransferSession::open(&state, i.clone()).is_err());
    let manifest = prepare_upload(
        &mut session,
        &mut cut,
        "",
        "2026-11-08T00:00:00.000Z",
        &Cancellation::default(),
    )
    .unwrap();
    assert!(
        prepare_upload(
            &mut session,
            &mut cut,
            "",
            "2026-11-08T00:00:00.000Z",
            &Cancellation::default()
        )
        .is_err()
    );
    let pending = session.cursor().unwrap();
    assert_eq!(
        pending.pending_generation,
        Some(manifest.data().generation_id.clone())
    );
    drop(session);
    drop(cut);
    drop(queue);
    let session = TransferSession::open(&state, i.clone()).unwrap();
    assert_eq!(
        session.cursor().unwrap().pending_generation,
        pending.pending_generation
    );
    let mut changed = i;
    changed.writer.as_mut().unwrap().epoch = 2;
    assert!(
        TransferSession::open(&state, changed)
            .unwrap()
            .cursor()
            .unwrap()
            .pending_generation
            .is_none()
    );
}
