use super::*;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub lineage_id: String,
    pub content_seq: String,
    pub schema_version: u32,
    pub storage_epoch: String,
}
impl From<&BackupRevision> for Revision {
    fn from(r: &BackupRevision) -> Self {
        Self {
            lineage_id: r.lineage_id.clone(),
            content_seq: r.content_seq.clone(),
            storage_epoch: r.storage_epoch.clone(),
            schema_version: 5,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chunk {
    pub sha256: String,
    pub size: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Database {
    #[serde(flatten)]
    pub file: Entry,
    pub chunk_size: u64,
    pub chunks: Vec<Chunk>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub target_id: String,
    pub notebook_id: String,
    pub task_id: String,
    pub completed_at: String,
    pub revision: Revision,
    pub name: String,
    pub database: Database,
    pub verification_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_full_verified_at: Option<String>,
    pub assets: Vec<Entry>,
    pub files: Vec<Entry>,
    #[serde(default)]
    pub cleanup: Vec<Entry>,
}
impl Entry {
    pub(super) fn validate(&self) -> Result<()> {
        let asset = asset_relative_path(&self.sha256)?;
        require(
            self.path == asset || self.path == format!("chunks/{}.bin", self.sha256),
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.invalid_managed_file_path"),
        )?;
        require(
            self.size <= SNAPSHOT_BYTES,
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.file_exceeds_the_limit"),
        )
    }
}
impl Manifest {
    pub fn validate(&self, target: &str, book: &str) -> Result<()> {
        require(
            self.format == "anynote.local-backup"
                && self.format_version == 3
                && self.target_id == target
                && self.notebook_id == book,
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.backup_version_or_identity_mismatch"),
        )?;
        for id in [target, book, &self.task_id, &self.revision.lineage_id] {
            valid_id(id)?;
        }
        require(
            self.revision.schema_version == 5
                && self.name.encode_utf16().count() <= 240
                && chrono::DateTime::parse_from_rfc3339(&self.completed_at).is_ok(),
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.invalid_manifest_metadata"),
        )?;
        require(
            self.verification_status == "verified-new-files"
                && self
                    .last_full_verified_at
                    .as_ref()
                    .is_none_or(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok()),
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.invalid_verification_status"),
        )?;
        let d = &self.database;
        asset_relative_path(&d.file.sha256)?;
        require(
            d.file.path == "notebook.sqlite"
                && d.chunk_size == CHUNK_BYTES
                && !d.chunks.is_empty()
                && d.chunks.len() <= 20480
                && self.assets.len() <= 100000
                && self.files.len() <= 120480
                && self.cleanup.len() <= 120480,
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.invalid_chunk_or_entry_count"),
        )?;
        let mut expected = BTreeMap::new();
        let mut size = 0u64;
        for (i, c) in d.chunks.iter().enumerate() {
            asset_relative_path(&c.sha256)?;
            require(
                c.size > 0
                    && c.size <= CHUNK_BYTES
                    && (i + 1 == d.chunks.len() || c.size == CHUNK_BYTES),
                "MANIFEST_INVALID",
                anynote_core::tr!("backup.invalid_ordered_chunk_size"),
            )?;
            size += c.size;
            let path = format!("chunks/{}.bin", c.sha256);
            if let Some(old) = expected.insert(path, (c.size, c.sha256.clone())) {
                require(
                    old.0 == c.size,
                    "MANIFEST_INVALID",
                    anynote_core::tr!("backup.conflicting_sizes_for_duplicate_chunk"),
                )?;
            }
        }
        require(
            size == d.file.size,
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.database_length_mismatch"),
        )?;
        for a in &self.assets {
            a.validate()?;
            require(
                a.path == asset_relative_path(&a.sha256)?
                    && expected
                        .insert(a.path.clone(), (a.size, a.sha256.clone()))
                        .is_none(),
                "MANIFEST_INVALID",
                anynote_core::tr!("backup.duplicate_attachment_or_invalid_path"),
            )?;
            size = size.checked_add(a.size).ok_or_else(|| {
                Error::new(
                    "MANIFEST_INVALID",
                    anynote_core::tr!("backup.backup_exceeds_the_limit"),
                )
            })?;
        }
        require(
            size <= SNAPSHOT_BYTES && expected.len() == self.files.len(),
            "MANIFEST_INVALID",
            anynote_core::tr!("backup.invalid_file_set_or_total_size"),
        )?;
        let mut seen = BTreeSet::new();
        for f in &self.files {
            f.validate()?;
            require(
                seen.insert(&f.path) && expected.get(&f.path) == Some(&(f.size, f.sha256.clone())),
                "MANIFEST_INVALID",
                anynote_core::tr!("backup.file_set_mismatch"),
            )?;
        }
        for f in &self.cleanup {
            f.validate()?;
            require(
                seen.insert(&f.path),
                "MANIFEST_INVALID",
                anynote_core::tr!("backup.cleanup_conflicts_with_current_files"),
            )?;
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pending {
    pub target_id: String,
    pub notebook_id: String,
    pub task_id: String,
    pub files: Vec<Entry>,
}
pub(super) fn valid_id(id: &str) -> Result<()> {
    require(
        uuid::Uuid::parse_str(id).is_ok() && id.len() == 36,
        "INVALID_INPUT",
        anynote_core::tr!("backup.invalid_uuid"),
    )
}
