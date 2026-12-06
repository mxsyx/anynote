use crate::cloud::{CloudResult, ensure, valid_uuid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Shared identity carried by every notebook in one manual backup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSet {
    pub id: String,
    pub created_at: String,
    pub notebooks: Vec<String>,
}

impl BackupSet {
    pub fn new(notebooks: Vec<String>) -> CloudResult<Self> {
        let set = Self {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            notebooks,
        };
        set.validate()?;
        Ok(set)
    }

    pub fn validate(&self) -> CloudResult<()> {
        ensure(
            valid_uuid(&self.id)
                && chrono::DateTime::parse_from_rfc3339(&self.created_at).is_ok()
                && !self.notebooks.is_empty()
                && self.notebooks.len() <= 1000
                && self.notebooks.iter().all(|id| valid_uuid(id))
                && self.notebooks.iter().collect::<BTreeSet<_>>().len() == self.notebooks.len(),
            "BACKUP_SET_INVALID",
        )
    }
}
