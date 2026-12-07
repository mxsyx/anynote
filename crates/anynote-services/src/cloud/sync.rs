use super::*;
use anynote_storage::notebook::*;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mutation {
    table: String,
    key: String,
    base_version: u64,
    row: Option<Value>,
    position: usize,
}
#[derive(Default, Serialize, Deserialize)]
struct PendingSync {
    mutations: Vec<Mutation>,
    local: Vec<NotebookRecord>,
}
#[derive(Deserialize)]
struct Changes {
    changes: Vec<SyncRecord>,
    cursor: u64,
    until: u64,
    more: bool,
}
pub(super) type RecordMap = BTreeMap<(String, String), SyncRecord>;
async fn changes(
    client: &CloudClient,
    book: &str,
    mut cursor: u64,
    cancel: &CancellationToken,
) -> CloudResult<(RecordMap, u64)> {
    let mut until = None;
    let mut records = BTreeMap::new();
    loop {
        check(cancel)?;
        let suffix = until.map(|n| format!("&until={n}")).unwrap_or_default();
        let page: Changes = serde_json::from_value(
            client
                .json(
                    Method::GET,
                    &format!("/v1/notebooks/{book}/changes?after={cursor}{suffix}"),
                    None,
                    cancel,
                )
                .await?,
        )?;
        ensure(
            page.cursor >= cursor
                && page.cursor <= page.until
                && until.is_none_or(|n| n == page.until)
                && (!page.more || page.cursor > cursor),
            "SYNC_CURSOR",
        )?;
        for record in page.changes {
            records.insert((record.table.clone(), record.key.clone()), record);
        }
        ensure(records.len() <= 100000, "SYNC_BUDGET")?;
        cursor = page.cursor;
        until = Some(page.until);
        if !page.more {
            break;
        }
    }
    Ok((records, cursor))
}
pub fn sync_session(client: &CloudClient, root: &Path, book: &str) -> CloudResult<TransferSession> {
    TransferSession::open(
        root,
        TransferIdentity {
            connection_id: client.connection.id.clone(),
            endpoint: client.connection.endpoint.clone(),
            notebook_id: book.into(),
        },
    )
}
async fn download_assets(
    client: &CloudClient,
    session: &TransferSession,
    book: &str,
    root: &Path,
    remote: &RecordMap,
    cancel: &CancellationToken,
) -> CloudResult<()> {
    for record in remote.values().filter(|r| r.table == "assets") {
        let Some(row) = &record.row else { continue };
        let hash = row["hash"]
            .as_str()
            .ok_or_else(|| CloudError::new("ASSET_HASH"))?;
        let size = row["size"]
            .as_u64()
            .ok_or_else(|| CloudError::new("ASSET_SIZE"))?;
        let path = asset_relative_path(hash)?;
        let destination = checked_local_path(root, &path)?;
        // A content hash is immutable; verify existing bytes before reusing them.
        if destination.exists()
            && super::download::hash_file(&destination, Some(size), cancel)
                .is_ok_and(|actual| actual == hash)
        {
            continue;
        }
        let asset = Asset {
            path,
            size,
            sha256: hash.into(),
            mime_type: None,
        };
        let cached = super::download::download_asset(
            client,
            session,
            "sync",
            &format!("/v1/notebooks/{book}/objects"),
            &asset,
            cancel,
        )
        .await?;
        check(cancel)?;
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut temporary = tempfile::NamedTempFile::new_in(destination.parent().unwrap())?;
        let mut source = fs::File::open(cached)?;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            use std::io::{Read, Write};
            check(cancel)?;
            let count = source.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            temporary.write_all(&buffer[..count])?;
        }
        temporary.as_file().sync_all()?;
        temporary
            .persist(&destination)
            .map_err(|e| CloudError::from(e.error))?;
        sync_directory(destination.parent().unwrap())?;
    }
    Ok(())
}
async fn push(
    client: &CloudClient,
    book: &str,
    mutations: &[Mutation],
    cancel: &CancellationToken,
) -> CloudResult<()> {
    if mutations.is_empty() {
        return Ok(());
    }
    let id = uuid::Uuid::new_v4();
    let base = format!("/v1/notebooks/{book}/sync/{id}");
    client
        .json(
            Method::POST,
            &base,
            Some(json!({"count":mutations.len()})),
            cancel,
        )
        .await?;
    let result = async {
        // Bound by both statement count and serialized bytes.
        let mut batch = Vec::new();
        let mut size = 0;
        for mutation in mutations {
            let bytes = serde_json::to_vec(mutation)?.len();
            ensure(bytes <= RECORD_BYTES as usize + 4096, "RECORD_BUDGET")?;
            if !batch.is_empty() && (batch.len() >= 40 || size + bytes > 2 * 1024 * 1024) {
                client
                    .json(
                        Method::PUT,
                        &format!("{base}/mutations"),
                        Some(json!({"mutations":batch})),
                        cancel,
                    )
                    .await?;
                batch.clear();
                size = 0;
            }
            batch.push(mutation);
            size += bytes;
        }
        if !batch.is_empty() {
            client
                .json(
                    Method::PUT,
                    &format!("{base}/mutations"),
                    Some(json!({"mutations":batch})),
                    cancel,
                )
                .await?;
        }
        client
            .json(Method::POST, &format!("{base}/commit"), None, cancel)
            .await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = client
            .json(Method::DELETE, &base, None, &CancellationToken::new())
            .await;
    }
    result
}

mod conflict;
use anynote_core::management::SyncResolution;
pub use conflict::{SyncConflict, SyncOutcome};

/// Three-way record merge. Conflicts preserve both copies and leave the local cursor unchanged.
pub async fn synchronize_notebook(
    client: &CloudClient,
    queue: &WriteQueue,
    state_root: &Path,
    book: &str,
    cancel: &CancellationToken,
) -> CloudResult<SyncOutcome> {
    synchronize(client, queue, state_root, book, cancel, None).await
}

pub async fn resolve_sync_conflict(
    client: &CloudClient,
    queue: &WriteQueue,
    state_root: &Path,
    book: &str,
    cancel: &CancellationToken,
    plan: &str,
    resolution: SyncResolution,
) -> CloudResult<SyncOutcome> {
    synchronize(
        client,
        queue,
        state_root,
        book,
        cancel,
        Some((plan, resolution)),
    )
    .await
}

async fn synchronize(
    client: &CloudClient,
    queue: &WriteQueue,
    state_root: &Path,
    book: &str,
    cancel: &CancellationToken,
    resolution: Option<(&str, SyncResolution)>,
) -> CloudResult<SyncOutcome> {
    let capabilities = client.test(cancel).await?;
    ensure(capabilities.has("record-sync-v1"), "SYNC_UNSUPPORTED")?;
    let connection = format!(
        "{}.{}",
        client.connection.id,
        digest(client.connection.endpoint.as_bytes())
    );
    let id = book.to_owned();
    let key = connection.clone();
    let (snapshot, root) = queue
        .submit(move |catalog| {
            let root = catalog.notebook_path(&id)?;
            Ok((catalog.notebook(&id)?.sync_snapshot(&key)?, root))
        })?
        .wait()?;
    let transfer = sync_session(client, state_root, book)?;
    let (incoming, _) = changes(client, book, snapshot.cursor, cancel).await?;
    let mut baseline: RecordMap = snapshot
        .baseline
        .iter()
        .cloned()
        .map(|r| ((r.table.clone(), r.key.clone()), r))
        .collect();
    let mut remote = baseline.clone();
    remote.extend(incoming);
    let mut local: BTreeMap<_, _> = snapshot
        .records
        .iter()
        .map(|r| ((r.table.clone(), r.key.clone()), r.row.clone()))
        .collect();
    // Recover accepted choices as well as uploads after a lost commit response.
    let pending = transfer
        .read_with_limit::<PendingSync>("sync.pending", SNAPSHOT_BYTES)?
        .unwrap_or_default();
    let previous: BTreeMap<_, _> = pending
        .local
        .iter()
        .map(|r| ((r.table.clone(), r.key.clone()), &r.row))
        .collect();
    for pending in pending.mutations {
        let key = (pending.table, pending.key);
        if let Some(current) = remote.get(&key)
            && current.row == pending.row
        {
            if local.get(&key) == previous.get(&key).copied() {
                if let Some(row) = &current.row {
                    local.insert(key.clone(), row.clone());
                } else {
                    local.remove(&key);
                }
            }
            baseline.insert(key, current.clone());
        }
    }
    let conflicts = conflict::conflicting_keys(&baseline, &local, &remote);
    let fingerprint = conflict::fingerprint(&snapshot.records, &remote)?;
    let choice = if let Some((plan, choice)) = resolution {
        ensure(fingerprint == plan, "SYNC_PLAN_CHANGED")?;
        Some(choice)
    } else {
        None
    };
    if !conflicts.is_empty() && choice.is_none() {
        return Ok(SyncOutcome::Conflict(SyncConflict::new(
            fingerprint,
            &conflicts,
            &local,
            &remote,
        )));
    }
    if choice == Some(SyncResolution::KeepBoth) {
        conflict::preserve_local(queue, &snapshot.records, &root, book, &fingerprint, cancel)?;
    }
    let keys: std::collections::BTreeSet<_> = local.keys().chain(remote.keys()).cloned().collect();
    let mut mutations = Vec::new();
    for key in keys {
        let before = baseline.get(&key).and_then(|r| r.row.as_ref());
        let here = local.get(&key);
        let there = remote.get(&key).and_then(|r| r.row.as_ref());
        let use_cloud = conflicts.contains(&key) && choice != Some(SyncResolution::KeepLocal);
        if conflicts.contains(&key) || (here != before && here != there) {
            mutations.push(Mutation {
                table: key.0.clone(),
                key: key.1.clone(),
                base_version: remote.get(&key).map_or(0, |r| r.version),
                row: if use_cloud {
                    there.cloned()
                } else {
                    here.cloned()
                },
                position: mutations.len(),
            });
        }
    }
    let mutation_keys: std::collections::BTreeSet<_> =
        mutations.iter().map(|m| (&m.table, &m.key)).collect();
    if mutations
        .iter()
        .any(|m| m.table == "nodes" && m.row.is_none())
    {
        ensure(capabilities.has("record-purge-v1"), "PURGE_UNSUPPORTED")?;
    }
    let pending = serde_json::to_vec(&PendingSync {
        mutations: mutations.clone(),
        local: snapshot
            .records
            .iter()
            .filter(|r| mutation_keys.contains(&(&r.table, &r.key)))
            .cloned()
            .collect(),
    })?;
    ensure(pending.len() as u64 <= SNAPSHOT_BYTES, "SYNC_BUDGET")?;
    transfer.write_bytes("sync.pending.json", &pending)?;
    drop(pending);
    for m in mutations.iter().filter(|m| m.table == "assets") {
        let Some(row) = &m.row else { continue };
        let hash = row["hash"]
            .as_str()
            .ok_or_else(|| CloudError::new("ASSET_HASH"))?;
        let size = row["size"]
            .as_u64()
            .ok_or_else(|| CloudError::new("ASSET_SIZE"))?;
        let source = checked_local_path(&root, &asset_relative_path(hash)?)?;
        check(cancel)?;
        let cached = transfer.path(&format!("objects/{hash}"))?;
        fs::create_dir_all(cached.parent().unwrap())?;
        if cached.exists() {
            fs::remove_file(&cached)?;
        }
        super::download::copy_checked(&source, &cached, size, hash, cancel)?;
        let path = format!("/v1/notebooks/{book}/assets/{hash}");
        if size <= OBJECT_BYTES {
            client
                .json_bytes(
                    Method::PUT,
                    &format!("{path}?size={size}"),
                    Some(fs::read(source)?),
                    cancel,
                )
                .await?;
        } else {
            super::upload::multipart(client, &transfer, &path, hash, size, cancel).await?;
        }
    }
    push(client, book, &mutations, cancel).await?;
    let (received, cursor) = changes(client, book, snapshot.cursor, cancel).await?;
    download_assets(client, &transfer, book, &root, &received, cancel).await?;
    check(cancel)?;
    let id = book.to_owned();
    let records: Vec<_> = received.into_values().collect();
    queue
        .submit(move |catalog| {
            catalog
                .notebook(&id)?
                .apply_sync(&connection, &snapshot.records, &records, cursor)
        })?
        .wait()?;
    transfer.write("sync.pending", &PendingSync::default())?;
    Ok(SyncOutcome::Completed)
}

/// Discover and publish a new replica under the remote UUID, unlike backup restore.
pub async fn download_synced_notebook(
    client: &CloudClient,
    queue: &WriteQueue,
    state_root: &Path,
    book: &str,
    cancel: &CancellationToken,
) -> CloudResult<()> {
    ensure(valid_uuid(book), "NOTEBOOK_IDENTITY")?;
    let root = queue
        .submit(|catalog| Ok(catalog.notebook_root().to_path_buf()))?
        .wait()?;
    let stage = tempfile::Builder::new()
        .prefix(".anynote-sync-")
        .tempdir_in(&root)?;
    let transfer = sync_session(client, state_root, book)?;
    let (remote, cursor) = changes(client, book, 0, cancel).await?;
    ensure(!remote.is_empty(), "NOTEBOOK_NOT_FOUND")?;
    download_assets(client, &transfer, book, stage.path(), &remote, cancel).await?;
    let records: Vec<_> = remote
        .values()
        .filter_map(|r| {
            r.row.clone().map(|row| NotebookRecord {
                table: r.table.clone(),
                key: r.key.clone(),
                row,
            })
        })
        .collect();
    create_from_records(stage.path(), &records, book)?;
    let check_book = ReadonlyNotebook::open(stage.path(), Some(book))?;
    check_book.integrity_check()?;
    drop(check_book);
    check(cancel)?;
    let source = stage.path().to_path_buf();
    let id = book.to_owned();
    let connection = format!(
        "{}.{}",
        client.connection.id,
        digest(client.connection.endpoint.as_bytes())
    );
    let remote: Vec<_> = remote.into_values().collect();
    queue
        .submit(move |catalog| {
            catalog.publish_synced_notebook(&source, &id)?;
            let book = catalog.notebook(&id)?;
            let snapshot = book.sync_snapshot(&connection)?;
            book.apply_sync(&connection, &snapshot.records, &remote, cursor)
        })?
        .wait()?;
    Ok(())
}

pub async fn synchronized_notebooks(
    client: &CloudClient,
    cancel: &CancellationToken,
) -> CloudResult<Vec<String>> {
    let mut result = Vec::new();
    let mut after = String::new();
    loop {
        let page = client
            .json(
                Method::GET,
                &format!("/v1/notebooks?after={after}"),
                None,
                cancel,
            )
            .await?;
        for book in page["notebooks"]
            .as_array()
            .ok_or_else(|| CloudError::new("SYNC_DISCOVERY"))?
        {
            let id = book["id"]
                .as_str()
                .filter(|id| valid_uuid(id))
                .ok_or_else(|| CloudError::new("NOTEBOOK_IDENTITY"))?;
            ensure(
                result.len() < 1000 && !result.iter().any(|v| v == id),
                "SYNC_DISCOVERY",
            )?;
            result.push(id.to_owned());
        }
        let Some(next) = page["cursor"].as_str() else {
            break;
        };
        ensure(valid_uuid(next) && next > after.as_str(), "SYNC_CURSOR")?;
        after = next.into();
    }
    Ok(result)
}
