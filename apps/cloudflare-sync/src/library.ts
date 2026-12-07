import type { WorkerEnv } from "@anynote/types/runtime.js";

// Project the current synchronized records; no separately published browse snapshot.
const active = `WITH RECURSIVE input(book,second,third) AS (VALUES(?,?,?)), nodes AS (
 SELECT row_json AS row FROM sync_records WHERE notebook_id=(SELECT book FROM input) AND table_name='nodes' AND row_json IS NOT NULL
), active(id) AS (
 SELECT json_extract(row,'$.id') FROM nodes WHERE json_extract(row,'$.parent_id') IS NULL AND json_extract(row,'$.deleted_at') IS NULL
 UNION SELECT json_extract(n.row,'$.id') FROM nodes n JOIN active a ON json_extract(n.row,'$.parent_id')=a.id WHERE json_extract(n.row,'$.deleted_at') IS NULL
)`;
export async function libraryTree(
  env: WorkerEnv,
  book: string,
  parent: string | null,
  page: number,
) {
  const rows = (
    await env.DB.prepare(
      `${active}
 SELECT n.row AS node,s.row_json AS note FROM nodes n JOIN active a ON json_extract(n.row,'$.id')=a.id
 LEFT JOIN sync_records s ON s.notebook_id=(SELECT book FROM input) AND s.table_name='notes' AND s.record_key=json_array(a.id)
 WHERE json_extract(n.row,'$.parent_id') IS (SELECT second FROM input) ORDER BY json_extract(n.row,'$.sort_key'),a.id LIMIT 101 OFFSET (SELECT third FROM input)`,
    )
      .bind(book, parent, page * 100)
      .all()
  ).results;
  return {
    nodes: rows.slice(0, 100).map((r) => {
      const n = JSON.parse(r.node),
        s = r.note ? JSON.parse(r.note) : null;
      return {
        id: n.id,
        parentId: n.parent_id,
        kind: n.kind,
        title: n.title,
        noteType: s?.note_type ?? null,
      };
    }),
    next: rows.length > 100 ? page + 1 : null,
  };
}
export async function libraryNote(env: WorkerEnv, book: string, id: string) {
  const row = await env.DB.prepare(
    `${active}
 SELECT n.row AS node,s.row_json AS note,r.row_json AS revision FROM nodes n JOIN active a ON json_extract(n.row,'$.id')=a.id
 JOIN sync_records s ON s.notebook_id=(SELECT book FROM input) AND s.table_name='notes' AND s.record_key=json_array(a.id)
 LEFT JOIN sync_records r ON r.notebook_id=(SELECT book FROM input) AND r.table_name='note_revisions' AND r.record_key=json_array(json_extract(s.row_json,'$.head_revision_id'))
 WHERE a.id=(SELECT second FROM input)`,
  )
    .bind(book, id, null)
    .first();
  if (!row) return null;
  const node = JSON.parse(row.node),
    note = JSON.parse(row.note),
    revision = row.revision ? JSON.parse(row.revision) : null;
  const resources = (
    await env.DB.prepare(
      `WITH input(book,second,third) AS (VALUES(?,?,?)), refs AS (
    SELECT json_extract(row_json,'$.resource_id') AS id,json_extract(row_json,'$.asset_hash') AS hash FROM sync_records
    WHERE notebook_id=(SELECT book FROM input) AND table_name='revision_resources' AND json_extract(row_json,'$.revision_id')=(SELECT second FROM input)
    UNION SELECT json_extract(row_json,'$.id'),json_extract(row_json,'$.asset_hash') FROM sync_records
    WHERE notebook_id=(SELECT book FROM input) AND table_name='resources' AND json_extract(row_json,'$.id')=(SELECT third FROM input)
    AND NOT EXISTS(SELECT 1 FROM sync_records WHERE notebook_id=(SELECT book FROM input) AND table_name='revision_resources' AND json_extract(row_json,'$.revision_id')=(SELECT second FROM input) AND json_extract(row_json,'$.resource_id')=(SELECT third FROM input))
  ) SELECT refs.id,refs.hash,json_extract(a.row_json,'$.size') AS size,json_extract(a.row_json,'$.mime') AS mime,json_extract(r.row_json,'$.original_name') AS name
  FROM refs JOIN sync_records r ON r.notebook_id=(SELECT book FROM input) AND r.table_name='resources' AND r.record_key=json_array(refs.id)
  JOIN sync_records a ON a.notebook_id=(SELECT book FROM input) AND a.table_name='assets' AND a.record_key=json_array(refs.hash)`,
    )
      .bind(book, note.head_revision_id, note.primary_resource_id)
      .all()
  ).results;
  return {
    id,
    title: node.title,
    noteType: note.note_type,
    revisionId: note.head_revision_id,
    body: revision?.body ?? "",
    primaryResourceId: note.primary_resource_id,
    resources,
  };
}
