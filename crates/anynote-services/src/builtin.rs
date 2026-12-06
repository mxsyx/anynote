//! Fixed business operations.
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
