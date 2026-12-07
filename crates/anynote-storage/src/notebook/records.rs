use super::*;
use rusqlite::{Connection, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};

pub const RECORD_TABLES: &[(&str, &[&str])] = &[
    ("notebook_meta", &["id"]),
    ("nodes", &["id"]),
    ("assets", &["hash"]),
    ("resources", &["id"]),
    ("notes", &["node_id"]),
    ("note_revisions", &["id"]),
    ("revision_resources", &["revision_id", "resource_id"]),
    ("annotations", &["id"]),
    (
        "note_links",
        &["source_note_id", "target_notebook_id", "target_note_id"],
    ),
    ("note_text", &["note_id"]),
    ("extension_data", &["extension_id", "key"]),
    ("capture_receipts", &["capture_id"]),
    ("import_reports", &["note_id"]),
];
pub const SYNC_SCHEMA: &str = "CREATE TABLE _cloud_sync_cursor(connection TEXT PRIMARY KEY,cursor INTEGER NOT NULL);
CREATE TABLE _cloud_sync_base(connection TEXT NOT NULL,table_name TEXT NOT NULL,record_key TEXT NOT NULL,version INTEGER NOT NULL,row_json TEXT,PRIMARY KEY(connection,table_name,record_key));";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotebookRecord {
    pub table: String,
    pub key: String,
    pub row: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncRecord {
    pub table: String,
    pub key: String,
    pub version: u64,
    pub row: Option<Value>,
}
#[derive(Clone, Debug)]
pub struct SyncSnapshot {
    pub records: Vec<NotebookRecord>,
    pub baseline: Vec<SyncRecord>,
    pub cursor: u64,
}
fn primary(table: &str) -> ReadResult<&'static [&'static str]> {
    RECORD_TABLES
        .iter()
        .find(|(name, _)| *name == table)
        .map(|(_, keys)| *keys)
        .ok_or_else(|| ReadError::invalid_input("同步数据表无效"))
}
fn key(table: &str, row: &Value) -> ReadResult<String> {
    Ok(serde_json::to_string(
        &primary(table)?.iter().map(|k| &row[*k]).collect::<Vec<_>>(),
    )?)
}
fn records(db: &Connection) -> ReadResult<Vec<NotebookRecord>> {
    let mut result = Vec::new();
    for (table, keys) in RECORD_TABLES {
        for mut row in model::rows(
            db,
            &format!("SELECT * FROM {table} ORDER BY {}", keys.join(",")),
            [],
        )? {
            // The local write sequence is a device counter, not shared notebook content.
            if *table == "notebook_meta" {
                row["content_seq"] = Value::from(0);
            }
            result.push(NotebookRecord {
                table: (*table).into(),
                key: key(table, &row)?,
                row,
            });
        }
    }
    Ok(result)
}
fn apply(db: &Connection, table: &str, record_key: &str, row: Option<&Value>) -> ReadResult<()> {
    let keys = primary(table)?;
    let values: Vec<Value> = serde_json::from_str(record_key)?;
    require(
        values.len() == keys.len() && values.iter().all(|v| v.as_str().is_some()),
        "同步记录主键无效",
    )?;
    if let Some(row) = row {
        require(key(table, row)? == record_key, "同步记录身份不匹配")?;
        let columns = model::rows(db, &format!("PRAGMA table_info({table})"), [])?;
        let names: Vec<_> = columns
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        let object = row
            .as_object()
            .ok_or_else(|| ReadError::invalid_input("同步记录无效"))?;
        require(
            object.len() == names.len() && names.iter().all(|n| object.contains_key(*n)),
            "同步记录字段无效",
        )?;
        let data = names
            .iter()
            .map(|n| sql_value(&row[*n]))
            .collect::<ReadResult<Vec<_>>>()?;
        let updates = names
            .iter()
            .filter(|n| !keys.contains(n) && !(table == "notebook_meta" && **n == "content_seq"))
            .map(|n| format!("{n}=excluded.{n}"))
            .collect::<Vec<_>>()
            .join(",");
        db.execute(
            &format!(
                "INSERT INTO {table}({}) VALUES({}) ON CONFLICT({}) DO UPDATE SET {updates}",
                names.join(","),
                vec!["?"; names.len()].join(","),
                keys.join(",")
            ),
            params_from_iter(data),
        )?;
    } else {
        require(table != "notebook_meta", "不能删除同步笔记本元数据")?;
        db.execute(
            &format!(
                "DELETE FROM {table} WHERE {}",
                keys.iter()
                    .map(|k| format!("{k}=?"))
                    .collect::<Vec<_>>()
                    .join(" AND ")
            ),
            params_from_iter(
                values
                    .iter()
                    .map(sql_value)
                    .collect::<ReadResult<Vec<_>>>()?,
            ),
        )?;
    }
    Ok(())
}
fn sql_value(value: &Value) -> ReadResult<rusqlite::types::Value> {
    Ok(match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        Value::Number(n) if n.as_i64().is_some() => {
            rusqlite::types::Value::Integer(n.as_i64().unwrap())
        }
        Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => {
            rusqlite::types::Value::Real(n.as_f64().unwrap())
        }
        _ => return Err(ReadError::invalid_input("同步字段类型无效")),
    })
}
fn rebuild_search(db: &Connection) -> ReadResult<()> {
    db.execute_batch("DELETE FROM fts_notes; INSERT INTO fts_notes(note_id,title,body) SELECT n.id,n.title,COALESCE(r.body,'') || char(10) || COALESCE((SELECT group_concat(a.quote || char(10) || a.body,char(10)) FROM annotations a WHERE a.note_id=n.id AND a.deleted_at IS NULL AND note.note_type<>'pdf'),'') FROM nodes n JOIN notes note ON note.node_id=n.id LEFT JOIN note_revisions r ON r.id=note.head_revision_id WHERE n.deleted_at IS NULL;")?;
    Ok(())
}
impl ReadonlyNotebook {
    pub fn cloud_records(&self) -> ReadResult<Vec<NotebookRecord>> {
        self.check_path()?;
        records(&self.db)
    }
}
impl WritableNotebook {
    pub fn sync_snapshot(&mut self, connection: &str) -> ReadResult<SyncSnapshot> {
        self.view.check_path()?;
        let exists: bool = self.view.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='_cloud_sync_cursor')",
            [],
            |r| r.get(0),
        )?;
        if !exists {
            self.view.db.execute_batch(SYNC_SCHEMA)?;
        }
        let baseline = model::rows(&self.view.db, "SELECT table_name,record_key,version,row_json FROM _cloud_sync_base WHERE connection=? ORDER BY table_name,record_key", [connection])?
            .into_iter().map(|r| Ok(SyncRecord { table: r["table_name"].as_str().unwrap().into(), key: r["record_key"].as_str().unwrap().into(), version: r["version"].as_u64().unwrap(), row: r["row_json"].as_str().map(serde_json::from_str).transpose()? })).collect::<ReadResult<Vec<_>>>()?;
        let cursor = self.view.db.query_row(
            "SELECT COALESCE((SELECT cursor FROM _cloud_sync_cursor WHERE connection=?),0)",
            [connection],
            |r| r.get(0),
        )?;
        Ok(SyncSnapshot {
            records: records(&self.view.db)?,
            baseline,
            cursor,
        })
    }
    pub fn apply_sync(
        &mut self,
        connection: &str,
        expected: &[NotebookRecord],
        remote: &[SyncRecord],
        cursor: u64,
    ) -> ReadResult<()> {
        self.view.check_path()?;
        let tx = self.view.db.unchecked_transaction()?;
        if records(&tx)? != expected {
            return Err(ReadError::new(
                ReadErrorKind::Conflict,
                "同步期间本地笔记已更改，请重试",
            ));
        }
        tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
        for r in remote {
            if r.row.is_none() && matches!(r.table.as_str(), "nodes" | "annotations") {
                let keys: Vec<String> = serde_json::from_str(&r.key)?;
                require(keys.len() == 1, "同步记录主键无效")?;
                tx.execute("DELETE FROM changes WHERE entity_id=?", [&keys[0]])?;
            }
            apply(&tx, &r.table, &r.key, r.row.as_ref())?;
            tx.execute("INSERT INTO _cloud_sync_base VALUES(?,?,?,?,?) ON CONFLICT(connection,table_name,record_key) DO UPDATE SET version=excluded.version,row_json=excluded.row_json", params![connection,r.table,r.key,r.version,r.row.as_ref().map(serde_json::to_string).transpose()?])?;
        }
        tx.execute("INSERT INTO _cloud_sync_cursor VALUES(?,?) ON CONFLICT(connection) DO UPDATE SET cursor=excluded.cursor", params![connection,cursor])?;
        if !remote.is_empty() {
            tx.execute("UPDATE notebook_meta SET content_seq=MAX(content_seq+1,COALESCE((SELECT MAX(applied_seq) FROM capture_receipts),0))", [])?;
            rebuild_search(&tx)?;
        }
        schema::validate(&tx, Some(&self.view.meta.id))?;
        self.view.verify_assets()?;
        self.view.verify_revision_closure()?;
        tx.commit()?;
        self.refresh_metadata()?;
        Ok(())
    }
}

pub fn create_from_records(
    directory: &Path,
    input: &[NotebookRecord],
    notebook_id: &str,
) -> ReadResult<()> {
    uuid(notebook_id)?;
    std::fs::create_dir_all(directory)?;
    let file = checked_local_path(directory, "notebook.sqlite")?;
    require(!file.exists(), "恢复目标数据库已存在")?;
    let mut db = Connection::open(file)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    let tx = db.transaction()?;
    tx.execute_batch(SCHEMA_V5)?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;")?;
    let mut seen = BTreeSet::new();
    for r in input {
        require(seen.insert((&r.table, &r.key)), "重复的同步记录")?;
        apply(&tx, &r.table, &r.key, Some(&r.row))?;
    }
    tx.execute("UPDATE notebook_meta SET content_seq=MAX(content_seq,COALESCE((SELECT MAX(applied_seq) FROM capture_receipts),0))", [])?;
    rebuild_search(&tx)?;
    schema::validate(&tx, Some(notebook_id))?;
    tx.commit()?;
    Ok(())
}
