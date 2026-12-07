use super::*;
use anynote_storage::notebook::SNAPSHOT_BYTES;
use reqwest::Method;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use tokio_util::sync::CancellationToken;

pub(super) async fn download_asset(
    client: &CloudClient,
    session: &TransferSession,
    cut: &str,
    base: &str,
    asset: &Asset,
    cancel: &CancellationToken,
) -> CloudResult<std::path::PathBuf> {
    let key = format!("download.ranges.{cut}.{}", asset.sha256);
    let saved = session.read::<Vec<String>>(&key)?.unwrap_or_default();
    let path = session.path(&format!("download.{cut}/asset.{}", asset.sha256))?;
    fs::create_dir_all(path.parent().unwrap())?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)?;
    let count = asset.size.div_ceil(RANGE_BYTES) as usize;
    let mut hashes = Vec::new();
    for prior in saved.iter().take(count) {
        tokio::task::yield_now().await;
        check(cancel)?;
        let size = RANGE_BYTES.min(asset.size - hashes.len() as u64 * RANGE_BYTES);
        let mut bytes = vec![0; size as usize];
        if file.read_exact(&mut bytes).is_err() || digest(&bytes) != *prior {
            break;
        }
        hashes.push(prior.clone());
    }
    let mut offset = (hashes.len() as u64 * RANGE_BYTES).min(asset.size);
    file.set_len(offset)?;
    file.seek(SeekFrom::Start(offset))?;
    for _ in hashes.len()..count {
        check(cancel)?;
        let size = RANGE_BYTES.min(asset.size - offset);
        let (_, _, bytes) = client
            .request(
                Method::GET,
                &format!("{base}/{}", asset.sha256),
                None,
                Some((offset, size, asset.size)),
                size as usize,
                cancel,
            )
            .await?;
        ensure(bytes.len() as u64 == size, "RANGE_SIZE")?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        hashes.push(digest(&bytes));
        session.write(&key, &hashes)?;
        offset += size;
    }
    drop(file);
    let verify_path = path.clone();
    let verify_cancel = cancel.clone();
    let size = asset.size;
    let hash =
        tokio::task::spawn_blocking(move || hash_file(&verify_path, Some(size), &verify_cancel))
            .await
            .map_err(|_| CloudError::new("RESTORE_WORKER"))??;
    if hash != asset.sha256 {
        session.write(&key, &Vec::<String>::new())?;
        fs::remove_file(&path)?;
        return Err(CloudError::new("ASSET_HASH"));
    }
    Ok(path)
}
pub(super) fn copy_checked(
    source: &Path,
    destination: &Path,
    size: u64,
    hash: &str,
    cancel: &CancellationToken,
) -> CloudResult<()> {
    let mut source = File::open(source)?;
    let mut dest = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)?;
    let mut hasher = Sha256::new();
    let mut total = 0;
    let mut bytes = vec![0; 64 * 1024];
    loop {
        check(cancel)?;
        let n = source.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure(total <= size, "ASSET_SIZE")?;
        hasher.update(&bytes[..n]);
        dest.write_all(&bytes[..n])?;
    }
    ensure(
        total == size && format!("{:x}", hasher.finalize()) == hash,
        "ASSET_HASH",
    )?;
    dest.sync_all()?;
    Ok(())
}
pub(super) fn hash_file(
    path: &Path,
    size: Option<u64>,
    cancel: &CancellationToken,
) -> CloudResult<String> {
    let mut file = File::open(path)?;
    ensure(
        file.metadata()?.is_file()
            && size.is_none_or(|n| file.metadata().is_ok_and(|m| m.len() == n)),
        "FILE_SIZE",
    )?;
    let mut hasher = Sha256::new();
    let mut bytes = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        check(cancel)?;
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure(total <= SNAPSHOT_BYTES, "FILE_BUDGET")?;
        hasher.update(&bytes[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
