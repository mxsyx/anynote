#![cfg(target_os = "linux")]

use anynote_services::credentials::{Error, OsSecretStore, SecretStore};

#[test]
fn unavailable_keyring_in_async_management_returns_error() {
    const CHILD: &str = "ANYNOTE_CREDENTIAL_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "unavailable_keyring_in_async_management_returns_error",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent/anynote-credential-test-bus",
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let id = uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            OsSecretStore.read(&id),
            Err(Error::CredentialUnavailable)
        ));
        assert!(matches!(
            OsSecretStore.write(&id, b"fixture-token"),
            Err(Error::CredentialUnavailable)
        ));
        assert!(matches!(
            OsSecretStore.read("invalid"),
            Err(Error::InvalidId)
        ));
        assert!(matches!(
            OsSecretStore.write("invalid", b"fixture-token"),
            Err(Error::InvalidId)
        ));
    });
}
