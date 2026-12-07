use anynote_storage::notebook::*;
use serde_json::json;
use std::{fs, path::Path};

#[test]
fn record_restore_and_sync_transactions_preserve_edits_and_cursor() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/tests/record-storage");
    fs::create_dir_all(&root).unwrap();
    let temp = tempfile::tempdir_in(root.canonicalize().unwrap()).unwrap();
    let queue = WriteQueue::open(temp.path(), 2).unwrap();
    let (book, note) = queue
        .submit(|catalog| {
            let book = catalog.create_notebook("Records")?.id;
            let note = catalog
                .notebook(&book)?
                .create_node(&CreateNode::note("Original", "Body"), &[])?
                .node
                .id;
            Ok((book, note))
        })
        .unwrap()
        .wait()
        .unwrap();
    let id = book.clone();
    let snapshot = queue
        .submit(move |catalog| catalog.notebook(&id)?.sync_snapshot("test.connection"))
        .unwrap()
        .wait()
        .unwrap();
    let stage = temp.path().join("copy");
    create_from_records(&stage, &snapshot.records, &book).unwrap();
    let restored = ReadonlyNotebook::open(&stage, Some(&book)).unwrap();
    assert_eq!(restored.note(&note).unwrap().node.title, "Original");
    drop(restored);
    let id = book.clone();
    let node = note.clone();
    queue
        .submit(move |catalog| {
            catalog.notebook(&id)?.save_note(
                &node,
                1,
                &NotePatch {
                    title: Some("New local edit".into()),
                    body: None,
                },
                &[],
            )?;
            Ok(())
        })
        .unwrap()
        .wait()
        .unwrap();
    let expected = snapshot.records;
    let id = book.clone();
    let error = queue
        .submit(move |catalog| {
            catalog
                .notebook(&id)?
                .apply_sync("test.connection", &expected, &[], 7)
        })
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(error.kind(), ReadErrorKind::Conflict);
    let id = book.clone();
    let node = note.clone();
    queue
        .submit(move |catalog| {
            let book = catalog.notebook(&id)?;
            let before = book.sync_snapshot("test.connection")?;
            assert_eq!(before.cursor, 0);
            let mut row = before
                .records
                .iter()
                .find(|r| r.table == "nodes" && r.row["id"] == node)
                .unwrap()
                .row
                .clone();
            row["parent_id"] = json!(uuid::Uuid::new_v4().to_string());
            let remote = SyncRecord {
                table: "nodes".into(),
                key: serde_json::to_string(&vec![node.clone()])?,
                version: 1,
                row: Some(row),
            };
            assert!(
                book.apply_sync("test.connection", &before.records, &[remote], 8)
                    .is_err()
            );
            assert_eq!(book.sync_snapshot("test.connection")?.cursor, 0);
            assert_eq!(book.read().note(&node)?.node.title, "New local edit");
            assert!(book.read().note(&node)?.node.parent_id.is_none());
            Ok(())
        })
        .unwrap()
        .wait()
        .unwrap();
}
