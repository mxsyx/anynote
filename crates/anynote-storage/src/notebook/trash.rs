use super::*;

impl WritableNotebook {
    /// Deletes one trashed subtree, or all trash. Shared resources and unrelated
    /// orphan files are retained; immutable backup archives are independent copies.
    pub fn purge_trash(&mut self, node: Option<&str>) -> ReadResult<usize> {
        if let Some(id) = node {
            write::input(
                self.view.note(id)?.node.deleted_at.is_some(),
                "只能永久删除回收站中的条目",
            )?;
        }
        let book = self.view.meta.id.clone();
        self.transaction(&book, "purgeTrash", |book| {
            let db = &book.view.db;
            db.execute_batch("PRAGMA defer_foreign_keys=ON;
                CREATE TEMP TABLE trash_removed(id TEXT PRIMARY KEY);
                CREATE TEMP TABLE trash_resources(id TEXT PRIMARY KEY);
                CREATE TEMP TABLE trash_assets(hash TEXT PRIMARY KEY);")?;
            db.execute("INSERT INTO trash_removed WITH RECURSIVE tree(id) AS (
                SELECT id FROM nodes WHERE deleted_at IS NOT NULL AND (?1 IS NULL OR id=?1)
                UNION SELECT n.id FROM nodes n JOIN tree t ON n.parent_id=t.id
                ) SELECT id FROM tree", [node])?;
            let live: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM nodes WHERE id IN (SELECT id FROM trash_removed) AND deleted_at IS NULL)", [], |r| r.get(0))?;
            write::input(!live, "条目已恢复，请刷新回收站")?;
            let count = db.query_row("SELECT count(*) FROM trash_removed", [], |r| r.get(0))?;
            db.execute_batch("INSERT OR IGNORE INTO trash_resources
                SELECT resource_id FROM revision_resources WHERE revision_id IN (SELECT id FROM note_revisions WHERE note_id IN (SELECT id FROM trash_removed))
                UNION SELECT primary_resource_id FROM notes WHERE node_id IN (SELECT id FROM trash_removed) AND primary_resource_id IS NOT NULL;
                INSERT OR IGNORE INTO trash_assets
                SELECT asset_hash FROM resources WHERE id IN (SELECT id FROM trash_resources)
                UNION SELECT asset_hash FROM revision_resources WHERE revision_id IN (SELECT id FROM note_revisions WHERE note_id IN (SELECT id FROM trash_removed))
                UNION SELECT target_asset_hash FROM annotations WHERE note_id IN (SELECT id FROM trash_removed)
                UNION SELECT asset_hash FROM note_text WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM extension_data WHERE
                    (extension_id='anynote.core.revision-meta' AND key IN (SELECT id FROM note_revisions WHERE note_id IN (SELECT id FROM trash_removed)))
                    OR (extension_id='anynote.ai.proposals' AND json_extract(value_json,'$.noteId') IN (SELECT id FROM trash_removed));
                DELETE FROM changes WHERE entity_id IN (SELECT id FROM annotations WHERE note_id IN (SELECT id FROM trash_removed));
                DELETE FROM annotations WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM note_text WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM import_reports WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM note_links WHERE source_note_id IN (SELECT id FROM trash_removed);
                DELETE FROM revision_resources WHERE revision_id IN (SELECT id FROM note_revisions WHERE note_id IN (SELECT id FROM trash_removed));
                DELETE FROM note_revisions WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM notes WHERE node_id IN (SELECT id FROM trash_removed);
                DELETE FROM nodes WHERE id IN (SELECT id FROM trash_removed);
                DELETE FROM fts_notes WHERE note_id IN (SELECT id FROM trash_removed);
                DELETE FROM changes WHERE entity_id IN (SELECT id FROM trash_removed);
                DELETE FROM resources WHERE id IN (SELECT id FROM trash_resources)
                    AND id NOT IN (SELECT resource_id FROM revision_resources UNION SELECT primary_resource_id FROM notes WHERE primary_resource_id IS NOT NULL);
                DELETE FROM assets WHERE hash IN (SELECT hash FROM trash_assets)
                    AND hash NOT IN (SELECT asset_hash FROM resources UNION SELECT asset_hash FROM revision_resources UNION SELECT target_asset_hash FROM annotations UNION SELECT asset_hash FROM note_text);
                DROP TABLE trash_assets;
                DROP TABLE trash_resources;
                DROP TABLE trash_removed;")?;
            // Capture receipts deliberately survive so pending captures cannot
            // recreate a permanently deleted note on the next intake.
            Ok(count)
        })
    }
}
