use anynote_services::{
    cloud::*,
    credentials::{Result as SecretResult, SecretStore},
};
use anynote_storage::runtime_state::RuntimeState;
use serde_json::json;
use std::{cell::RefCell, collections::BTreeMap, fs, path::Path};
use zeroize::Zeroizing;
fn temp() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/tests/services/cloud");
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
fn synchronized_transfer_lease_is_exclusive_and_scoped_to_notebook() {
    let root = temp();
    let c = connection();
    let identity = TransferIdentity {
        connection_id: c.id.clone(),
        endpoint: c.endpoint.clone(),
        notebook_id: id(),
    };
    let first = TransferSession::open(root.path(), identity.clone()).unwrap();
    assert!(TransferSession::open(root.path(), identity.clone()).is_err());
    let mut other = identity.clone();
    other.notebook_id = id();
    assert!(TransferSession::open(root.path(), other).is_ok());
    drop(first);
    assert!(TransferSession::open(root.path(), identity).is_ok());
}
