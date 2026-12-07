use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
pub const RECORD_BYTES: u64 = 1024 * 1024;
pub const OBJECT_BYTES: u64 = 20 * 1024 * 1024;
pub const PART_BYTES: u64 = 32 * 1024 * 1024;
pub const RANGE_BYTES: u64 = 16 * 1024 * 1024;
pub const STATE_BYTES: usize = 20 * 1024 * 1024;
pub const JS_SAFE: u64 = 9_007_199_254_740_991;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}
pub(crate) fn hash_valid(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// JSON.stringify ordering differs from capture canonical(): array-index keys first,
/// other keys in insertion order. Unsafe numbers must never acquire a rounded identity.
pub fn stringify(value: &Value) -> CloudResult<String> {
    Ok(match value {
        Value::Object(map) => {
            let mut indices = map
                .keys()
                .filter_map(|k| {
                    k.parse::<u32>()
                        .ok()
                        .filter(|n| *n < u32::MAX && n.to_string() == *k)
                        .map(|n| (n, k))
                })
                .collect::<Vec<_>>();
            indices.sort_by_key(|(n, _)| *n);
            let mut keys = indices.iter().map(|(_, k)| *k).collect::<Vec<_>>();
            let indexed: BTreeSet<_> = indices.iter().map(|(_, k)| *k).collect();
            keys.extend(map.keys().filter(|k| !indexed.contains(k)));
            let entries = keys
                .into_iter()
                .map(|k| {
                    Ok(format!(
                        "{}:{}",
                        serde_json::to_string(k)?,
                        stringify(&map[k])?
                    ))
                })
                .collect::<CloudResult<Vec<_>>>()?;
            format!("{{{}}}", entries.join(","))
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(stringify)
                .collect::<CloudResult<Vec<_>>>()?
                .join(",")
        ),
        Value::Number(n) => {
            let f = n.as_f64().ok_or_else(|| CloudError::new("JSON_NUMBER"))?;
            ensure(
                f.is_finite() && f.abs() <= JS_SAFE as f64,
                "JSON_UNSAFE_NUMBER",
            )?;
            ryu_js::Buffer::new().format(f).into()
        }
        _ => serde_json::to_string(value)?,
    })
}
