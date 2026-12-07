//! Isolated cloud protocol driver. Test paths and endpoint supplied by the harness.
use anynote_services::cloud::*;
use anynote_storage::notebook::*;
use serde_json::{Value, json};
use std::path::Path;
use tokio_util::sync::CancellationToken;
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input: Value =
        serde_json::from_slice(&std::fs::read(std::env::args().nth(1).ok_or("input")?)?)?;
    let result = run(input).await;
    println!(
        "{}",
        match result {
            Ok(v) => json!({"ok":v}),
            Err(e) => json!({"error":e.code,"status":e.status,"retryAfterMs":e.retry_after_ms}),
        }
    );
    Ok(())
}
async fn run(input: Value) -> CloudResult<Value> {
    let string = |key: &str| {
        input[key]
            .as_str()
            .ok_or_else(|| CloudError::new("PROBE_INPUT"))
    };
    let op = string("operation")?;
    if op == "stringify" {
        return Ok(json!(stringify(&input["value"])?));
    }
    let root = Path::new(string("root")?);
    std::fs::create_dir_all(root)?;
    if op == "init" {
        let queue = WriteQueue::open(Path::new(string("dataRoot")?), 2)?;
        let (book, note) = queue
            .submit(|catalog| {
                let book = catalog.create_notebook("Sync acceptance")?;
                let note = catalog
                    .notebook(&book.id)?
                    .create_node(&CreateNode::note("Acceptance", "Initial"), &[])?;
                Ok((book.id, note.node.id))
            })?
            .wait()?;
        return Ok(json!({"notebook":book,"note":note}));
    }
    if op == "purge" || op == "trash" || op == "restore" {
        let queue = WriteQueue::open(Path::new(string("dataRoot")?), 2)?;
        let book = string("notebook")?.to_owned();
        let note = input["note"].as_str().map(str::to_owned);
        let op = op.to_owned();
        queue
            .submit(move |catalog| {
                let book = catalog.notebook(&book)?;
                match op.as_str() {
                    "purge" => {
                        book.purge_trash(note.as_deref())?;
                    }
                    "trash" => {
                        book.trash_node(note.as_deref().unwrap())?;
                    }
                    _ => {
                        book.restore_node(note.as_deref().unwrap())?;
                    }
                }
                Ok(())
            })?
            .wait()?;
        return Ok(json!(true));
    }
    if op == "edit" {
        let queue = WriteQueue::open(Path::new(string("dataRoot")?), 2)?;
        let book = string("notebook")?.to_owned();
        let note = string("note")?.to_owned();
        let body = string("body")?.to_owned();
        queue
            .submit(move |catalog| {
                let book = catalog.notebook(&book)?;
                let revision = book.read().note(&note)?.node.revision;
                book.save_note(
                    &note,
                    revision,
                    &NotePatch {
                        title: None,
                        body: Some(body),
                    },
                    &[],
                )?;
                Ok(())
            })?
            .wait()?;
        return Ok(json!(true));
    }
    let connection: RecoveryConnection = serde_json::from_value(input["connection"].clone())?;
    let client = CloudClient::new(
        connection,
        &std::env::var("ANYNOTE_TEST_CLOUD_TOKEN").map_err(|_| CloudError::new("TOKEN"))?,
    )?;
    let cancel = CancellationToken::new();
    if let Some(ms) = input["cancelAfterMs"].as_u64() {
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            c.cancel();
        });
    }
    if op == "test" {
        return Ok(json!({"capabilities":client.test(&cancel).await?.capabilities}));
    }
    if op == "sync" || op == "sync-download" || op == "sync-resolve" {
        let queue = WriteQueue::open(Path::new(string("dataRoot")?), 2)?;
        if op == "sync" || op == "sync-resolve" {
            let outcome = if op == "sync-resolve" {
                resolve_sync_conflict(
                    &client,
                    &queue,
                    root,
                    string("notebook")?,
                    &cancel,
                    string("plan")?,
                    serde_json::from_value(input["resolution"].clone())?,
                )
                .await?
            } else {
                synchronize_notebook(&client, &queue, root, string("notebook")?, &cancel).await?
            };
            if let SyncOutcome::Conflict(conflict) = outcome {
                return Ok(json!({"conflict":conflict}));
            }
        } else {
            download_synced_notebook(&client, &queue, root, string("notebook")?, &cancel).await?;
        }
        return Ok(json!(true));
    }
    if op == "consume" {
        let queue = WriteQueue::open(Path::new(string("dataRoot")?), 2)?;
        let session = sync_session(&client, root, string("notebook")?)?;
        return Ok(json!(
            consume_captures(
                &client,
                &session,
                &queue,
                string("notebook")?,
                root,
                &cancel
            )
            .await?
        ));
    }
    Err(CloudError::new("PROBE_INPUT"))
}
