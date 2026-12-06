use super::*;
use crate::backup_set::BackupSet;
use cap_std::{ambient_authority, fs::Dir};

#[derive(Serialize, Deserialize)]
pub struct BackupBatch {
    pub set: BackupSet,
    target_id: String,
}

impl BackupBatch {
    pub fn target(&self, root: &Target) -> Result<Target> {
        valid_id(&self.set.id)?;
        valid_id(&self.target_id)?;
        Ok(Target {
            id: self.target_id.clone(),
            path: checked_local_path(
                &root.path,
                &format!("batches/{}/AnynoteBackup", self.set.id),
            )?,
            volume: root.volume.clone(),
        })
    }
}

pub fn create_batch(root: &Target, set: BackupSet, probe: &dyn VolumeProbe) -> Result<BackupBatch> {
    set.validate()
        .map_err(|e| Error::new(&e.code, anynote_core::tr!("backup.invalid_backup_record")))?;
    let session = Session::open(root, &[], probe)?;
    let parent = checked_local_path(&root.path, "batches")?;
    fs::create_dir_all(&parent)?;
    let path = checked_local_path(&parent, &format!(".creating-{}", set.id))?;
    fs::create_dir(&path)?;
    let target = initialize_target(&path, &[], probe)?;
    let batch = BackupBatch {
        set,
        target_id: target.id,
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path.join("batch.json"))?;
    file.write_all(&serde_json::to_vec(&batch)?)?;
    file.sync_all()?;
    drop(file);
    sync_tree(&path)?;
    session.guard()?;
    fs::rename(&path, checked_local_path(&parent, &batch.set.id)?)?;
    anynote_storage::notebook::sync_directory(&parent)?;
    session.guard()?;
    Ok(batch)
}

pub fn open_batch(root: &Target, id: &str, probe: &dyn VolumeProbe) -> Result<BackupBatch> {
    valid_id(id)?;
    let session = Session::open(root, &[], probe)?;
    let path = checked_local_path(&root.path, &format!("batches/{id}"))?;
    let batch: BackupBatch = io::read_json(
        &Dir::open_ambient_dir(path, ambient_authority())?,
        "batch.json",
    )?;
    batch
        .set
        .validate()
        .map_err(|e| Error::new(&e.code, anynote_core::tr!("backup.invalid_backup_record")))?;
    require(
        batch.set.id == id,
        "MANIFEST_INVALID",
        anynote_core::tr!("backup.backup_record_identity_mismatch"),
    )?;
    batch.target(root)?;
    session.guard()?;
    Ok(batch)
}

pub fn list_batches(root: &Target, probe: &dyn VolumeProbe) -> Result<Vec<BackupBatch>> {
    let session = Session::open(root, &[], probe)?;
    let path = checked_local_path(&root.path, "batches")?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let mut ids = Vec::new();
    for entry in fs::read_dir(path)? {
        let id = entry?.file_name().to_string_lossy().into_owned();
        if uuid::Uuid::parse_str(&id).is_ok() {
            require(
                ids.len() < 10000,
                "BACKUP_LIMIT",
                anynote_core::tr!("backup.too_many_backup_records"),
            )?;
            ids.push(id);
        }
    }
    drop(session);
    let mut batches = ids
        .iter()
        .map(|id| open_batch(root, id, probe))
        .collect::<Result<Vec<_>>>()?;
    batches.sort_by(|a, b| {
        b.set
            .created_at
            .cmp(&a.set.created_at)
            .then(b.set.id.cmp(&a.set.id))
    });
    Ok(batches)
}

pub fn batch_complete(root: &Target, batch: &BackupBatch, probe: &dyn VolumeProbe) -> Result<bool> {
    let books = list_backups(&batch.target(root)?, probe)?;
    Ok(books.len() == batch.set.notebooks.len()
        && books
            .iter()
            .all(|(id, _, _)| batch.set.notebooks.contains(id)))
}
