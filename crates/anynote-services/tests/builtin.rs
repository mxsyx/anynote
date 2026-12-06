use anynote_core::backend::ErrorCode;
use anynote_services::config_migration::plugins;
use anynote_storage::notebook::*;
use serde_json::json;
use std::{fs, path::Path};
use tokio_util::sync::CancellationToken;

fn fixture() -> (tempfile::TempDir, WriteQueue, String, Note) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/rm20");
    fs::create_dir_all(&root).unwrap();
    let dir = tempfile::tempdir_in(root.canonicalize().unwrap()).unwrap();
    let queue = WriteQueue::open(dir.path(), 8).unwrap();
    let (book, note) = queue
        .submit(|catalog| {
            let book = catalog.create_notebook("阅读")?.id;
            let note = catalog
                .notebook(&book)?
                .create_node(&CreateNode::note("阅读记录 📚", "A📚e\u{301}\r\n"), &[])?;
            Ok((book, note))
        })
        .unwrap()
        .wait()
        .unwrap();
    (dir, queue, book, note)
}
#[test]
fn known_business_requires_exact_manifest_and_checksum() {
    let records: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/builtin/known-manifests.json"
    ))
    .unwrap();
    assert_eq!(records.len(), 9);
    for mut record in records {
        assert!(plugins::is_known_business(&record));
        record["manifest"]["name"] = json!("modified");
        assert!(!plugins::is_known_business(&record));
    }
    assert!(!plugins::is_known_business(
        &json!({"manifest":{"id":"user.required"},"checksum":"anything"})
    ));
}
#[test]
fn trusted_examples_need_source_checksums_too() {
    let path = "packages/extension-host/src/examples/reading-template.ts";
    let source = include_bytes!("../../../tests/fixtures/legacy-business/reading-template.ts.txt");
    assert!(plugins::is_known_source(path, source));
    let mut changed = source.to_vec();
    changed.push(b' ');
    assert!(!plugins::is_known_source(path, &changed));
    assert!(!plugins::is_known_source("user/required.ts", source));
}

#[test]
fn legacy_goal_versions_convert_without_overwriting_native_preferences() {
    for (version, field) in [("0.1.0", "target"), ("0.1.1", "goal")] {
        let (_dir, queue, book, _note) = fixture();
        let entries: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/rust-migration/config/known-state-mappings.json"
        ))
        .unwrap();
        let entry = entries
            .into_iter()
            .find(|e| {
                e["manifest"]["id"] == "garden.preferences" && e["manifest"]["version"] == version
            })
            .unwrap();
        let row: plugins::LegacyState = serde_json::from_value(json!({"extension_id":"garden.preferences","key":"settings:form","schema_version":1,"revision":3,"value_json":json!({"format":"anynote.extension-settings.v1","schemaChecksum":entry["settingsChecksum"],"values":{"heading":"旧目标",field:8,"enabled":false}}).to_string()})).unwrap();
        queue
            .submit(move |catalog| {
                let b = catalog.notebook(&book)?;
                anynote_services::builtin::migrate_state(b, &entry.to_string(), &row).unwrap();
                let (revision, mut p) = b.read().builtin_preferences()?;
                assert_eq!(p.heading, "旧目标");
                assert_eq!(p.goal, 8);
                assert!(!p.enabled);
                assert!(!p.remote_embed);
                p.goal = 10;
                b.set_builtin_preferences(revision, &p)?;
                assert!(
                    anynote_services::builtin::migrate_state(b, &entry.to_string(), &row).is_err()
                );
                assert_eq!(b.read().builtin_preferences()?.1.goal, 10);
                Ok(())
            })
            .unwrap()
            .wait()
            .unwrap();
    }
}

#[tokio::test]
async fn cancelled_public_network_businesses_keep_cancelled_error() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert_eq!(
        anynote_services::builtin::public_text("https://example.com/", &cancel)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::Cancelled
    );
    let card = anynote_core::video::VideoCard::parse("https://example.com/").unwrap();
    assert_eq!(
        anynote_services::video::fetch(&card, &cancel)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::Cancelled
    );
}
