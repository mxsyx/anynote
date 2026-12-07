use std::fmt;
use zeroize::Zeroizing;

#[derive(Debug)]
pub enum Error {
    InvalidId,
    CredentialUnavailable,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "invalid credential id",
            Self::CredentialUnavailable => "system credential store unavailable",
        })
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

pub const SECRET_SERVICE: &str = "app.anynote.credentials";

pub trait SecretStore {
    fn read(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn write(&self, id: &str, value: &[u8]) -> Result<()>;
}
/// Blocking OS calls: use a backend worker, never the UI or dispatch thread.
pub struct OsSecretStore;
fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
fn entry(id: &str) -> Result<keyring::Entry> {
    if !valid_id(id) {
        return Err(Error::InvalidId);
    }
    keyring::Entry::new(SECRET_SERVICE, &format!("secret.{id}"))
        .map_err(|_| Error::CredentialUnavailable)
}
impl SecretStore for OsSecretStore {
    fn read(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        access_keyring(|| match entry(id)?.get_secret() {
            Ok(value) => Ok(Some(Zeroizing::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Error::CredentialUnavailable),
        })
    }
    fn write(&self, id: &str, value: &[u8]) -> Result<()> {
        access_keyring(|| {
            entry(id)?
                .set_secret(value)
                .map_err(|_| Error::CredentialUnavailable)
        })
    }
}

fn access_keyring<T: Send>(operation: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    // Linux keyring's synchronous API starts its own Tokio runtime. Management
    // workers also drive a runtime, so keyring must run on an unentered thread.
    #[cfg(target_os = "linux")]
    if tokio::runtime::Handle::try_current().is_ok() {
        return std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("anynote-credentials".into())
                .spawn_scoped(scope, operation)
                .map_err(|_| Error::CredentialUnavailable)?
                .join()
                .map_err(|_| Error::CredentialUnavailable)?
        });
    }
    operation()
}
