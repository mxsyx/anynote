//! Fixed business operations; manifests are used only by the offline state converter.
use anynote_core::backend::{ErrorCode, ServiceError, ServiceResult};
use anynote_storage::notebook::*;
use tokio_util::sync::CancellationToken;

pub fn storage_error(error: ReadError) -> ServiceError {
    ServiceError::new(match error.kind() {
        ReadErrorKind::Conflict => ErrorCode::Conflict,
        ReadErrorKind::NotFound => ErrorCode::NotFound,
        ReadErrorKind::InvalidInput => ErrorCode::InvalidRequest,
        ReadErrorKind::Cancelled => ErrorCode::Cancelled,
        _ => ErrorCode::Storage,
    })
}
fn invalid() -> ServiceError {
    ServiceError::new(ErrorCode::InvalidRequest)
}

pub async fn public_text(url: &str, cancel: &CancellationToken) -> ServiceResult<String> {
    if url.len() > 4000 {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    let download = crate::network::download(url, 128 * 1024, 10_000, cancel, &mut bytes)
        .await
        .map_err(|error| {
            ServiceError::new(if error.cancelled {
                ErrorCode::Cancelled
            } else {
                ErrorCode::InvalidRequest
            })
        })?;
    let mime = download.content_type.split(';').next().unwrap_or("").trim();
    if !matches!(mime, "text/plain" | "text/markdown" | "application/json") {
        return Err(invalid());
    }
    String::from_utf8(bytes).map_err(|_| invalid())
}

/// A checksum-verified conversion must be explicitly supplied; legacy IDs alone never select code.
pub fn migrate_state(
    book: &mut WritableNotebook,
    entry: &str,
    row: &crate::config_migration::plugins::LegacyState,
) -> ServiceResult<()> {
    let converted = crate::config_migration::plugins::convert_state(entry, row)
        .map_err(|_| invalid())?
        .converted
        .ok_or_else(invalid)?;
    let (key, value) = if converted.key == "anynote.reading.session" {
        ("reading.session", converted.values)
    } else {
        let (_, mut prefs) = book.read().builtin_preferences().map_err(storage_error)?;
        prefs.heading = converted.values["heading"]
            .as_str()
            .ok_or_else(invalid)?
            .into();
        prefs.goal = converted.values["goal"].as_u64().ok_or_else(invalid)? as u32;
        prefs.enabled = converted.values["enabled"].as_bool().ok_or_else(invalid)?;
        (
            "notebook.preferences",
            serde_json::to_value(prefs).map_err(|_| invalid())?,
        )
    };
    book.import_builtin_state(key, &value)
        .map_err(storage_error)
}
