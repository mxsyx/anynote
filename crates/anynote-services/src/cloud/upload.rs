use super::*;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Read,
};
use tokio_util::sync::CancellationToken;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    part_number: u64,
    etag: String,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Multipart {
    upload_id: String,
    parts: Vec<Part>,
}
pub(super) async fn multipart(
    client: &CloudClient,
    session: &TransferSession,
    path: &str,
    hash: &str,
    size: u64,
    cancel: &CancellationToken,
) -> CloudResult<()> {
    let key = format!("upload.parts.{hash}");
    let query = format!("?size={size}");
    for attempt in 0..2 {
        let mut saved = match session.read::<Multipart>(&key)? {
            Some(saved) => saved,
            None => {
                let response = client
                    .json(
                        Method::POST,
                        &format!("{path}/multipart{query}"),
                        None,
                        cancel,
                    )
                    .await?;
                let upload_id = response["uploadId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 2048)
                    .ok_or_else(|| CloudError::new("UPLOAD_ID"))?
                    .to_owned();
                let saved = Multipart {
                    upload_id,
                    parts: vec![],
                };
                session.write(&key, &saved)?;
                saved
            }
        };
        let id: String = url::form_urlencoded::byte_serialize(saved.upload_id.as_bytes()).collect();
        let endpoint = format!("{path}/multipart/{id}");
        let result: CloudResult<()> = async {
            let mut file = File::open(session.path(&format!("objects/{hash}"))?)?;
            ensure(file.metadata()?.len() == size, "SOURCE_CHANGED")?;
            let mut hasher = Sha256::new();
            let mut parts = Vec::new();
            for i in 0..size.div_ceil(PART_BYTES) {
                check(cancel)?;
                let mut bytes = vec![0; PART_BYTES.min(size - i * PART_BYTES) as usize];
                file.read_exact(&mut bytes)?;
                hasher.update(&bytes);
                let sha256 = digest(&bytes);
                if let Some(prior) = saved.parts.get(i as usize) {
                    ensure(
                        prior.part_number == i + 1 && prior.sha256 == sha256,
                        "SOURCE_CHANGED",
                    )?;
                }
                // v1 has no list-parts endpoint: idempotently PUT each part to confirm R2 state.
                let part = client
                    .json_bytes(
                        Method::PUT,
                        &format!("{endpoint}/{}{query}", i + 1),
                        Some(bytes),
                        cancel,
                    )
                    .await?;
                ensure(part["partNumber"] == i + 1, "PART_NUMBER")?;
                let etag = part["etag"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 1024)
                    .ok_or_else(|| CloudError::new("PART_ETAG"))?
                    .to_owned();
                parts.push(Part {
                    part_number: i + 1,
                    etag,
                    sha256,
                });
                saved.parts = parts
                    .iter()
                    .map(|p| Part {
                        part_number: p.part_number,
                        etag: p.etag.clone(),
                        sha256: p.sha256.clone(),
                    })
                    .collect();
                session.write(&key, &saved)?;
            }
            ensure(format!("{:x}", hasher.finalize()) == hash, "SOURCE_CHANGED")?;
            client
                .json(
                    Method::POST,
                    &format!("{endpoint}{query}"),
                    Some(json!({"parts":parts})),
                    cancel,
                )
                .await?;
            Ok(())
        }
        .await;
        match result {
            Err(e) if e.code == "UPLOAD_SESSION_MISSING" && attempt == 0 => {
                fs::remove_file(session.path(&format!("{key}.json"))?)?;
            }
            other => return other,
        }
    }
    Err(CloudError::new("UPLOAD_SESSION_MISSING"))
}
