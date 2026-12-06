//! Statically shipped notebook commands and settings. No executable declarations.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct NotebookPreferences {
    pub heading: String,
    pub goal: u32,
    pub enabled: bool,
    pub whiteboard: bool,
    pub video: bool,
    pub html: bool,
    pub remote_embed: bool,
}
impl Default for NotebookPreferences {
    fn default() -> Self {
        Self {
            heading: tr!("builtin.reading_goal").into(),
            goal: 3,
            enabled: true,
            whiteboard: true,
            video: true,
            html: true,
            remote_embed: false,
        }
    }
}
impl NotebookPreferences {
    pub fn is_valid(&self) -> bool {
        self.heading.encode_utf16().count() <= 80 && (1..=100).contains(&self.goal)
    }
}
