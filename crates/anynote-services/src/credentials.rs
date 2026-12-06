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
/// Blocking OS calls: use the backend credential worker, never a UI/Tokio runtime thread.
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
        match entry(id)?.get_secret() {
            Ok(value) => Ok(Some(Zeroizing::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Error::CredentialUnavailable),
        }
    }
    fn write(&self, id: &str, value: &[u8]) -> Result<()> {
        entry(id)?
            .set_secret(value)
            .map_err(|_| Error::CredentialUnavailable)
    }
}
