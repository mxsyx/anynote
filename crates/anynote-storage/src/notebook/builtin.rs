use super::{
    write::{SAFE_INTEGER, conflict, input},
    *,
};
use anynote_core::builtin::NotebookPreferences;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const NAMESPACE: &str = "anynote.builtin";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuiltinValue {
    revision: i64,
    value: Value,
}
impl BuiltinValue {
    pub fn revision(&self) -> i64 {
        self.revision
    }
    pub fn value(&self) -> &Value {
        &self.value
    }
}

impl ReadonlyNotebook {
    pub fn builtin_value(&self, key: &str) -> ReadResult<Option<BuiltinValue>> {
        self.check_path()?;
        self.db.query_row(
            "SELECT revision,value_json,schema_version FROM extension_data WHERE extension_id=? AND key=?",
            params![NAMESPACE,key], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?))
        ).optional()?.map(|(revision, raw, version)| {
            input(version == 1, "内置状态版本不受支持")?;
            Ok(BuiltinValue { revision, value: serde_json::from_str(&raw)? })
        }).transpose()
    }
    pub fn builtin_preferences(&self) -> ReadResult<(i64, NotebookPreferences)> {
        match self.builtin_value("notebook.preferences")? {
            Some(row) => {
                let p: NotebookPreferences = serde_json::from_value(row.value)?;
                input(p.is_valid(), "阅读目标无效")?;
                Ok((row.revision, p))
            }
            None => Ok((0, NotebookPreferences::default())),
        }
    }
}

impl WritableNotebook {
    pub fn set_builtin_preferences(
        &mut self,
        expected: i64,
        preferences: &NotebookPreferences,
    ) -> ReadResult<i64> {
        input(
            preferences.is_valid(),
            "阅读目标应为 1–100，标题不能超过 80 个 UTF-16 单元",
        )?;
        self.transaction("notebook.preferences", "builtin-settings", |book| {
            book.put_builtin(
                "notebook.preferences",
                expected,
                &serde_json::to_value(preferences)?,
            )
        })
    }
    pub(crate) fn put_builtin(&self, key: &str, expected: i64, value: &Value) -> ReadResult<i64> {
        input((0..SAFE_INTEGER).contains(&expected), "设置版本无效")?;
        let current = self.view.builtin_value(key)?.map_or(0, |r| r.revision);
        conflict(current == expected)?;
        let raw = serde_json::to_string(value)?;
        input(raw.len() <= 16 * 1024 * 1024, "内置数据过大")?;
        self.view.db.execute("INSERT INTO extension_data(extension_id,key,value_json) VALUES(?,?,?) ON CONFLICT(extension_id,key) DO UPDATE SET value_json=excluded.value_json,revision=revision+1",params![NAMESPACE,key,raw])?;
        Ok(expected + 1)
    }
}
