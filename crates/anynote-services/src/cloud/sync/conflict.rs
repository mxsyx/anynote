use super::*;
use std::collections::{BTreeMap, BTreeSet};

type RecordKey = (String, String);
type LocalRecords = BTreeMap<RecordKey, Value>;

pub enum SyncOutcome {
    Completed,
    Conflict(SyncConflict),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncConflict {
    plan: String,
    subjects: Vec<String>,
}
impl SyncConflict {
    pub fn plan(&self) -> &str {
        &self.plan
    }
    pub fn subjects(&self) -> &[String] {
        &self.subjects
    }
    pub(super) fn new(
        plan: String,
        keys: &BTreeSet<RecordKey>,
        local: &LocalRecords,
        remote: &RecordMap,
    ) -> Self {
        let mut subjects = BTreeSet::new();
        for key in keys {
            let row = local
                .get(key)
                .or_else(|| remote.get(key).and_then(|r| r.row.as_ref()));
            let node = row.and_then(|row| match key.0.as_str() {
                "nodes" => row["id"].as_str(),
                "notes" => row["node_id"].as_str(),
                _ => row["note_id"].as_str(),
            });
            let title = node
                .and_then(|id| {
                    let key = ("nodes".into(), json!([id]).to_string());
                    local
                        .get(&key)
                        .or_else(|| remote.get(&key).and_then(|r| r.row.as_ref()))
                        .and_then(|row| row["title"].as_str())
                })
                .or_else(|| row.and_then(|r| r["name"].as_str()));
            subjects.insert(
                title
                    .unwrap_or(anynote_core::tr!("management.sync.notebook_data"))
                    .to_owned(),
            );
        }
        Self {
            plan,
            subjects: subjects.into_iter().collect(),
        }
    }
}

pub(super) fn fingerprint(local: &[NotebookRecord], remote: &RecordMap) -> CloudResult<String> {
    Ok(digest(&serde_json::to_vec(&(
        local,
        remote.values().collect::<Vec<_>>(),
    ))?))
}

pub(super) fn conflicting_keys(
    base: &RecordMap,
    local: &LocalRecords,
    remote: &RecordMap,
) -> BTreeSet<RecordKey> {
    local
        .keys()
        .chain(remote.keys())
        .filter(|key| {
            let before = base.get(*key).and_then(|r| r.row.as_ref());
            let here = local.get(*key);
            let there = remote.get(*key).and_then(|r| r.row.as_ref());
            here != before && there != before && here != there
        })
        .cloned()
        .collect()
}

// Keep a full local notebook because a conflict can involve folders, deletions and
// shared assets as well as note bodies. A stable ID makes retries reuse one copy.
pub(super) fn preserve_local(
    queue: &WriteQueue,
    records: &[NotebookRecord],
    source: &Path,
    book: &str,
    plan: &str,
    cancel: &CancellationToken,
) -> CloudResult<()> {
    let id = uuid::Uuid::parse_str(&plan[..32])
        .map_err(|_| CloudError::new("SYNC_PLAN_INVALID"))?
        .to_string();
    let copy_id = id.clone();
    let root = queue
        .submit(move |catalog| {
            if catalog
                .catalog_entries()?
                .iter()
                .any(|entry| entry.id == copy_id)
            {
                return Ok(None);
            }
            Ok(Some(catalog.notebook_root().to_path_buf()))
        })?
        .wait()?;
    let Some(root) = root else {
        return Ok(());
    };
    let stage = tempfile::Builder::new()
        .prefix(".anynote-conflict-")
        .tempdir_in(root)?;
    let mut copied = records.to_vec();
    for record in &mut copied {
        match record.table.as_str() {
            "notebook_meta" => {
                record.row["id"] = json!(id);
                let name: String = record.row["name"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(100)
                    .collect();
                record.row["name"] =
                    json!(anynote_core::tr!("management.sync.local_copy_name", name));
                record.key = json!([id]).to_string();
            }
            "note_links" if record.row["target_notebook_id"] == book => {
                record.row["target_notebook_id"] = json!(id);
                record.key = json!([
                    record.row["source_note_id"],
                    id,
                    record.row["target_note_id"]
                ])
                .to_string();
            }
            "note_revisions" => {
                if let Some(body) = record.row["body"].as_str() {
                    record.row["body"] = json!(body.replace(
                        &format!("anynote://notebook/{book}/"),
                        &format!("anynote://notebook/{id}/")
                    ));
                }
            }
            "assets" => {
                check(cancel)?;
                let hash = record.row["hash"]
                    .as_str()
                    .ok_or_else(|| CloudError::new("ASSET_HASH"))?;
                let size = record.row["size"]
                    .as_u64()
                    .ok_or_else(|| CloudError::new("ASSET_SIZE"))?;
                let path = asset_relative_path(hash)?;
                let destination = checked_local_path(stage.path(), &path)?;
                fs::create_dir_all(destination.parent().unwrap())?;
                super::super::download::copy_checked(
                    &checked_local_path(source, &path)?,
                    &destination,
                    size,
                    hash,
                    cancel,
                )?;
            }
            _ => {}
        }
    }
    create_from_records(stage.path(), &copied, &id)?;
    ReadonlyNotebook::open(stage.path(), Some(&id))?.integrity_check()?;
    check(cancel)?;
    let stage_path = stage.path().to_path_buf();
    let expected = records.to_vec();
    let original = book.to_owned();
    queue
        .submit(move |catalog| {
            if catalog.notebook(&original)?.read().cloud_records()? != expected {
                return Err(ReadError::invalid_input("同步期间本地笔记已更改"));
            }
            catalog.publish_synced_notebook(&stage_path, &id)?;
            Ok(())
        })?
        .wait()?;
    Ok(())
}
