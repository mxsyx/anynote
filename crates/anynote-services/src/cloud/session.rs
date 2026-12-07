use super::*;
use anynote_storage::notebook::{checked_local_path, sync_directory};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferIdentity {
    pub connection_id: String,
    pub endpoint: String,
    pub notebook_id: String,
}
impl TransferIdentity {
    pub fn validate(&self) -> CloudResult<()> {
        ensure(
            [&self.connection_id, &self.notebook_id]
                .iter()
                .all(|v| valid_uuid(v)),
            "TRANSFER_IDENTITY",
        )?;
        RecoveryConnection {
            id: self.connection_id.clone(),
            name: "transfer".into(),
            endpoint: self.endpoint.clone(),
            allow_insecure: true,
        }
        .validate()?;
        Ok(())
    }
}
/// Exclusive OS lease releases on process death. Files are private, bounded and fsynced.
pub struct TransferSession {
    pub(crate) root: PathBuf,
    identity: TransferIdentity,
    _lease: File,
}
impl TransferSession {
    pub fn open(root: &Path, identity: TransferIdentity) -> CloudResult<Self> {
        identity.validate()?;
        let key = digest(&serde_json::to_vec(&identity)?);
        let base = checked_local_path(root, "cloud.transfers")?;
        fs::create_dir_all(&base)?;
        private_dir(&base)?;
        let lock = checked_local_path(&base, &format!("{key}.lock"))?;
        let lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)?;
        lease
            .try_lock()
            .map_err(|_| CloudError::new("TRANSFER_BUSY"))?;
        let path = checked_local_path(&base, &key)?;
        fs::create_dir_all(&path)?;
        private_dir(&path)?;
        let session = Self {
            root: path,
            identity,
            _lease: lease,
        };
        if let Some(prior) = session.read::<TransferIdentity>("transfer.identity")? {
            ensure(prior == session.identity, "TRANSFER_IDENTITY")?;
        } else {
            session.write("transfer.identity", &session.identity)?;
        }
        Ok(session)
    }
    pub fn identity(&self) -> &TransferIdentity {
        &self.identity
    }
    pub(crate) fn bind(&self, client: &CloudClient) -> CloudResult<()> {
        ensure(
            self.identity.connection_id == client.connection.id
                && self.identity.endpoint == client.connection.endpoint,
            "TRANSFER_CONNECTION",
        )
    }
    pub(crate) fn path(&self, name: &str) -> CloudResult<PathBuf> {
        Ok(checked_local_path(&self.root, name)?)
    }
    pub(crate) fn read<T: serde::de::DeserializeOwned>(&self, key: &str) -> CloudResult<Option<T>> {
        self.read_with_limit(key, STATE_BYTES as u64)
    }
    pub(crate) fn read_with_limit<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
        limit: u64,
    ) -> CloudResult<Option<T>> {
        let path = self.path(&format!("{key}.json"))?;
        match File::open(path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
                ensure(bytes.len() as u64 <= limit, "STATE_BUDGET")?;
                Ok(Some(serde_json::from_slice(&bytes)?))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub(crate) fn write<T: Serialize>(&self, key: &str, value: &T) -> CloudResult<()> {
        self.write_bytes(&format!("{key}.json"), &serde_json::to_vec(value)?)
    }
    pub(crate) fn write_bytes(&self, name: &str, bytes: &[u8]) -> CloudResult<()> {
        let path = self.path(name)?;
        let parent = path.parent().ok_or_else(|| CloudError::new("STATE_PATH"))?;
        fs::create_dir_all(parent)?;
        private_dir(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|e| CloudError::from(e.error))?;
        sync_directory(parent)?;
        Ok(())
    }
}

fn private_dir(path: &Path) -> CloudResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_pending_larger_than_manifest_survives_restart() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/tests/cloud-session");
        fs::create_dir_all(&root).unwrap();
        let dir = tempfile::tempdir_in(root.canonicalize().unwrap()).unwrap();
        let identity = TransferIdentity {
            connection_id: uuid::Uuid::new_v4().to_string(),
            endpoint: "https://sync.example".into(),
            notebook_id: uuid::Uuid::new_v4().to_string(),
        };
        let payload = "x".repeat(STATE_BYTES + 1);
        let session = TransferSession::open(dir.path(), identity.clone()).unwrap();
        session.write("sync.pending", &payload).unwrap();
        drop(session);
        let session = TransferSession::open(dir.path(), identity).unwrap();
        assert!(session.read::<String>("sync.pending").is_err());
        assert_eq!(
            session
                .read_with_limit::<String>(
                    "sync.pending",
                    anynote_storage::notebook::SNAPSHOT_BYTES,
                )
                .unwrap(),
            Some(payload),
        );
    }
}
