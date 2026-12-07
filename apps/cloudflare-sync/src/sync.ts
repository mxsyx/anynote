import { resourceIds } from "@anynote/protocol/markdown.js";
import type { WorkerEnv, WorkerStatement } from "@anynote/types/runtime.js";
import { recordTables } from "@anynote/protocol/cloud-objects.js";
import { multipart } from "./multipart.js";
import { uploadSessions } from "./upload-sessions.js";
import { gate, state } from "./database.js";

const reply = (body: unknown, status = 200) =>
  Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const hash = /^[0-9a-f]{64}$/;
const encoder = new TextEncoder();
function fail(code: string, status = 400): never {
  throw Object.assign(Error(code), { status });
}
function canonical(value: unknown): string {
  if (Array.isArray(value)) return "[" + value.map(canonical).join(",") + "]";
  if (value !== null && typeof value === "object")
    return (
      "{" +
      Object.entries(value)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([k, v]) => JSON.stringify(k) + ":" + canonical(v))
        .join(",") +
      "}"
    );
  return JSON.stringify(value);
}
const primary: Record<string, string[]> = {
  notebook_meta: ["id"],
  nodes: ["id"],
  assets: ["hash"],
  resources: ["id"],
  notes: ["node_id"],
  note_revisions: ["id"],
  revision_resources: ["revision_id", "resource_id"],
  annotations: ["id"],
  note_links: ["source_note_id", "target_notebook_id", "target_note_id"],
  note_text: ["note_id"],
  extension_data: ["extension_id", "key"],
  capture_receipts: ["capture_id"],
  import_reports: ["note_id"],
};
const columns: Record<string, string[]> = {
  notebook_meta: [
    "id",
    "name",
    "icon",
    "cover_color",
    "schema_version",
    "content_seq",
    "created_at",
  ],
  nodes: [
    "id",
    "parent_id",
    "kind",
    "title",
    "sort_key",
    "revision",
    "created_at",
    "updated_at",
    "deleted_at",
    "deleted_by",
  ],
  assets: ["hash", "size", "mime"],
  resources: ["id", "asset_hash", "original_name", "revision"],
  notes: [
    "node_id",
    "note_type",
    "head_revision_id",
    "primary_resource_id",
    "source_uri",
  ],
  note_revisions: ["id", "note_id", "body", "created_at", "actor"],
  revision_resources: ["revision_id", "resource_id", "asset_hash"],
  annotations: [
    "id",
    "note_id",
    "target_asset_hash",
    "page",
    "selector_json",
    "quote",
    "body",
    "color",
    "revision",
    "created_at",
    "deleted_at",
  ],
  note_links: [
    "source_note_id",
    "target_notebook_id",
    "target_note_id",
    "anchor",
  ],
  note_text: ["note_id", "asset_hash", "body"],
  extension_data: [
    "extension_id",
    "key",
    "value_json",
    "schema_version",
    "revision",
  ],
  capture_receipts: ["capture_id", "digest", "note_id", "applied_seq"],
  import_reports: ["note_id", "report_json"],
};
const nullable = new Set([
  "parent_id",
  "deleted_at",
  "deleted_by",
  "head_revision_id",
  "primary_resource_id",
  "source_uri",
  "anchor",
]);
const numeric = new Set([
  "schema_version",
  "content_seq",
  "created_at",
  "sort_key",
  "revision",
  "updated_at",
  "deleted_at",
  "size",
  "page",
  "applied_seq",
]);
export function validateRecord(
  book: string,
  table: string,
  key: string,
  row: any,
) {
  if (
    !recordTables.includes(table) ||
    typeof key !== "string" ||
    key.length > 2048
  )
    fail("RECORD_IDENTITY");
  const keys = JSON.parse(key);
  if (
    !Array.isArray(keys) ||
    JSON.stringify(keys) !== key ||
    keys.length !== primary[table].length ||
    !keys.every((v) => typeof v === "string" && v.length > 0)
  )
    fail("RECORD_KEY");
  if (row === null) {
    if (table === "notebook_meta") fail("NOTEBOOK_DELETE_UNSUPPORTED");
    return;
  }
  if (
    !row ||
    typeof row !== "object" ||
    Array.isArray(row) ||
    Object.keys(row).length !== columns[table].length
  )
    fail("RECORD_FIELDS");
  for (const field of columns[table]) {
    const v = row[field];
    if (v === null && nullable.has(field)) continue;
    if (
      numeric.has(field)
        ? field === "sort_key"
          ? typeof v !== "number" || !Number.isFinite(v)
          : !Number.isSafeInteger(v)
        : typeof v !== "string"
    )
      fail("RECORD_FIELD_TYPE");
  }
  if (JSON.stringify(primary[table].map((k) => row[k])) !== key)
    fail("RECORD_IDENTITY");
  if (
    table === "notebook_meta" &&
    (row.id !== book ||
      row.schema_version !== 5 ||
      !row.name.trim() ||
      row.name.length > 240)
  )
    fail("NOTEBOOK_IDENTITY");
  if (
    table === "nodes" &&
    ((row.parent_id !== null && !uuid.test(row.parent_id)) ||
      (row.deleted_by !== null && !uuid.test(row.deleted_by)) ||
      (row.deleted_at !== null && row.deleted_at < 0) ||
      row.created_at < 0 ||
      row.updated_at < 0 ||
      !uuid.test(row.id) ||
      !["note", "folder"].includes(row.kind) ||
      row.revision < 1 ||
      row.title.length > 240)
  )
    fail("NODE_INVALID");
  if (
    table === "notes" &&
    !["markdown", "pdf", "image"].includes(row.note_type)
  )
    fail("NOTE_TYPE");
  if (
    table === "assets" &&
    (!hash.test(row.hash) || row.size < 0 || row.size > 20 * 1024 ** 3)
  )
    fail("ASSET_INVALID");
  if (encoder.encode(canonical({ table, key, row })).length > 1024 ** 2)
    fail("RECORD_BUDGET", 413);
}
async function json(request: Request) {
  if (Number(request.headers.get("content-length")) > 5 * 1024 ** 2)
    fail("REQUEST_BUDGET", 413);
  if (!request.body) return {};
  const reader = request.body.getReader();
  let size = 0;
  const chunks = [];
  try {
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      size += part.value.length;
      if (size > 5 * 1024 ** 2) fail("REQUEST_BUDGET", 413);
      chunks.push(part.value);
    }
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const part of chunks) {
    bytes.set(part, at);
    at += part.length;
  }
  return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
}
const record = (r: any) => ({
  table: r.table_name,
  key: r.record_key,
  version: r.version,
  row: r.row_json === null ? null : JSON.parse(r.row_json),
});

function closureGuards(
  env: WorkerEnv,
  book: string,
  guard: string,
): WorkerStatement[] {
  const references: [string, string, string, string][] = [
    ["nodes", "parent_id", "nodes", "id"],
    ["resources", "asset_hash", "assets", "hash"],
    ["notes", "node_id", "nodes", "id"],
    ["notes", "head_revision_id", "note_revisions", "id"],
    ["notes", "primary_resource_id", "resources", "id"],
    ["note_revisions", "note_id", "notes", "node_id"],
    ["revision_resources", "revision_id", "note_revisions", "id"],
    ["revision_resources", "resource_id", "resources", "id"],
    ["revision_resources", "asset_hash", "assets", "hash"],
    ["annotations", "note_id", "notes", "node_id"],
    ["annotations", "target_asset_hash", "assets", "hash"],
    ["note_links", "source_note_id", "notes", "node_id"],
    ["note_text", "note_id", "notes", "node_id"],
    ["note_text", "asset_hash", "assets", "hash"],
    ["import_reports", "note_id", "notes", "node_id"],
  ];
  const conditions = references.map(
    ([from, field, to, id]) =>
      `NOT EXISTS(SELECT 1 FROM sync_records a WHERE a.notebook_id=? AND a.table_name='${from}' AND a.row_json IS NOT NULL AND json_extract(a.row_json,'$.${field}') IS NOT NULL AND NOT EXISTS(SELECT 1 FROM sync_records b WHERE b.notebook_id=a.notebook_id AND b.table_name='${to}' AND b.row_json IS NOT NULL AND json_extract(b.row_json,'$.${id}')=json_extract(a.row_json,'$.${field}')))`,
  );
  conditions.push(
    "EXISTS(SELECT 1 FROM sync_records WHERE notebook_id=? AND table_name='notebook_meta' AND row_json IS NOT NULL)",
  );
  conditions.push(
    "NOT EXISTS(SELECT 1 FROM sync_records a WHERE a.notebook_id=? AND a.table_name='assets' AND a.row_json IS NOT NULL AND NOT EXISTS(SELECT 1 FROM asset_catalog c WHERE c.notebook_id=a.notebook_id AND c.hash=json_extract(a.row_json,'$.hash') AND c.size=json_extract(a.row_json,'$.size') AND c.verified=1))",
  );
  conditions.push(
    "NOT EXISTS(SELECT 1 FROM sync_records a JOIN sync_records b ON b.notebook_id=a.notebook_id AND b.table_name='nodes' AND json_extract(b.row_json,'$.id')=json_extract(a.row_json,'$.parent_id') WHERE a.notebook_id=? AND a.table_name='nodes' AND a.row_json IS NOT NULL AND json_extract(b.row_json,'$.kind')<>'folder')",
  );
  conditions.push(
    "NOT EXISTS(SELECT 1 FROM sync_records a WHERE a.notebook_id=? AND a.table_name='nodes' AND json_extract(a.row_json,'$.kind')='note' AND NOT EXISTS(SELECT 1 FROM sync_records b WHERE b.notebook_id=a.notebook_id AND b.table_name='notes' AND json_extract(b.row_json,'$.node_id')=json_extract(a.row_json,'$.id')))",
  );
  conditions.push(
    "NOT EXISTS(SELECT 1 FROM sync_records a JOIN sync_records b ON b.notebook_id=a.notebook_id AND b.table_name='note_revisions' AND json_extract(b.row_json,'$.id')=json_extract(a.row_json,'$.head_revision_id') WHERE a.notebook_id=? AND a.table_name='notes' AND json_extract(b.row_json,'$.note_id')<>json_extract(a.row_json,'$.node_id'))",
  );
  conditions.push(
    "NOT EXISTS(WITH RECURSIVE tree(id,parent,path,cycle) AS (SELECT json_extract(row_json,'$.id'),json_extract(row_json,'$.parent_id'),'|'||json_extract(row_json,'$.id')||'|',0 FROM sync_records WHERE notebook_id=? AND table_name='nodes' AND row_json IS NOT NULL UNION ALL SELECT tree.id,json_extract(n.row_json,'$.parent_id'),tree.path||json_extract(n.row_json,'$.id')||'|',instr(tree.path,'|'||json_extract(n.row_json,'$.id')||'|')>0 FROM tree JOIN sync_records n ON n.notebook_id=? AND n.table_name='nodes' AND json_extract(n.row_json,'$.id')=tree.parent WHERE tree.cycle=0) SELECT 1 FROM tree WHERE cycle=1)",
  );
  return [
    env.DB.prepare(
      `INSERT INTO transaction_guard SELECT ?,CASE WHEN ${conditions.join(" AND ")} THEN 1 ELSE 0 END`,
    ).bind(
      guard,
      ...conditions.flatMap((c) =>
        Array.from({ length: (c.match(/\?/g) || []).length }, () => book),
      ),
    ),
    env.DB.prepare("DELETE FROM transaction_guard WHERE id=?").bind(guard),
  ];
}
async function commit(env: WorkerEnv, book: string, id: string) {
  const run = await env.DB.prepare(
    "SELECT * FROM sync_runs WHERE notebook_id=? AND id=?",
  )
    .bind(book, id)
    .first();
  if (!run) fail("SYNC_RUN_MISSING", 404);
  if (run.status === "committed") return reply({ committed: true });
  const conflicts = (
    await env.DB.prepare(
      "SELECT m.table_name,m.record_key,r.version,r.row_json FROM sync_mutations m LEFT JOIN sync_records r ON r.notebook_id=m.notebook_id AND r.table_name=m.table_name AND r.record_key=m.record_key WHERE m.notebook_id=? AND m.run_id=? AND COALESCE(r.version,0)<>m.base_version AND (r.version IS NULL OR r.row_json IS NOT m.row_json) LIMIT 100",
    )
      .bind(book, id)
      .all()
  ).results;
  if (conflicts.length)
    return reply(
      {
        error: "SYNC_CONFLICT",
        conflicts: conflicts.map((r) => ({
          table: r.table_name,
          key: r.record_key,
          version: r.version || 0,
        })),
      },
      409,
    );
  const guard = crypto.randomUUID();
  const selected =
    "FROM sync_mutations m LEFT JOIN sync_records r ON r.notebook_id=m.notebook_id AND r.table_name=m.table_name AND r.record_key=m.record_key WHERE m.notebook_id=? AND m.run_id=? AND (r.version IS NULL OR r.row_json IS NOT m.row_json)";
  try {
    await env.DB.batch([
      gate(
        env,
        book,
        guard,
        "EXISTS(SELECT 1 FROM sync_runs WHERE notebook_id=? AND id=? AND status='staging') AND (SELECT count(*) FROM sync_mutations WHERE notebook_id=? AND run_id=?)=? AND NOT EXISTS(SELECT 1 FROM sync_mutations m LEFT JOIN sync_records r ON r.notebook_id=m.notebook_id AND r.table_name=m.table_name AND r.record_key=m.record_key WHERE m.notebook_id=? AND m.run_id=? AND COALESCE(r.version,0)<>m.base_version AND (r.version IS NULL OR r.row_json IS NOT m.row_json))",
        [book, id, book, id, run.count, book, id],
      ),
      env.DB.prepare(
        "INSERT INTO sync_changes(notebook_id,table_name,record_key,version,row_json) SELECT m.notebook_id,m.table_name,m.record_key,COALESCE(r.version,0)+1,m.row_json " +
          selected +
          " ORDER BY m.position",
      ).bind(book, id),
      env.DB.prepare(
        "INSERT INTO sync_records SELECT m.notebook_id,m.table_name,m.record_key,COALESCE(r.version,0)+1,m.row_json " +
          selected +
          " ON CONFLICT(notebook_id,table_name,record_key) DO UPDATE SET version=excluded.version,row_json=excluded.row_json",
      ).bind(book, id),
      ...closureGuards(env, book, guard + ".closure"),
      // Keep sequence/version tombstones for offline devices, but remove the
      // deleted content from every older change-feed entry in the same commit.
      env.DB.prepare(
        "UPDATE sync_changes SET row_json=NULL WHERE notebook_id=? AND row_json IS NOT NULL AND EXISTS(SELECT 1 FROM sync_mutations m WHERE m.notebook_id=sync_changes.notebook_id AND m.run_id=? AND m.table_name=sync_changes.table_name AND m.record_key=sync_changes.record_key AND m.row_json IS NULL)",
      ).bind(book, id),
      env.DB.prepare(
        "UPDATE sync_runs SET status='committed' WHERE notebook_id=? AND id=?",
      ).bind(book, id),
      env.DB.prepare(
        "UPDATE captures SET status='synced',claim_id=NULL,claim_until=0 WHERE notebook_id=? AND status='applied' AND EXISTS(SELECT 1 FROM sync_records r WHERE r.notebook_id=captures.notebook_id AND r.table_name='capture_receipts' AND r.record_key=json_array(captures.id) AND json_extract(r.row_json,'$.digest')=captures.digest AND json_extract(r.row_json,'$.note_id')=captures.note_id)",
      ).bind(book),
      env.DB.prepare(
        "DELETE FROM sync_mutations WHERE notebook_id=? AND run_id=?",
      ).bind(book, id),
      env.DB.prepare(
        "UPDATE notebook_state SET revision=revision+1 WHERE notebook_id=?",
      ).bind(book),
      env.DB.prepare("DELETE FROM transaction_guard WHERE id=?").bind(guard),
    ]);
  } catch {
    fail("SYNC_CONFLICT_OR_INVALID_REFERENCES", 409);
  }
  return reply({ committed: true });
}
async function writeRecords(
  env: WorkerEnv,
  book: string,
  mutations: { table: string; key: string; row: any; baseVersion: number }[],
) {
  await state(env, book);
  const id = crypto.randomUUID();
  for (const m of mutations) {
    validateRecord(book, m.table, m.key, m.row);
    if (!Number.isSafeInteger(m.baseVersion) || m.baseVersion < 0)
      fail("RECORD_VERSION_REQUIRED", 428);
  }
  await env.DB.batch([
    env.DB.prepare(
      "INSERT INTO sync_runs(notebook_id,id,count) VALUES(?,?,?)",
    ).bind(book, id, mutations.length),
    ...mutations.map((m, i) =>
      env.DB.prepare("INSERT INTO sync_mutations VALUES(?,?,?,?,?,?,?)").bind(
        book,
        id,
        i,
        m.table,
        m.key,
        m.baseVersion,
        m.row === null ? null : canonical(m.row),
      ),
    ),
  ]);
  const result = await commit(env, book, id);
  if (result.status !== 200)
    await env.DB.batch([
      env.DB.prepare(
        "DELETE FROM sync_mutations WHERE notebook_id=? AND run_id=?",
      ).bind(book, id),
      env.DB.prepare(
        "DELETE FROM sync_runs WHERE notebook_id=? AND id=? AND status='staging'",
      ).bind(book, id),
    ]);
  return result;
}
async function noteRoutes(
  request: Request,
  env: WorkerEnv,
  book: string,
  tail: string,
  url: URL,
): Promise<Response | null> {
  const route = tail.match(/^\/notes(?:\/([0-9a-f-]{36}))?$/);
  if (!route) return null;
  const id = route[1];
  if (!id && request.method === "GET") {
    const after = url.searchParams.get("after") || "";
    const rows = (
      await env.DB.prepare(
        "SELECT * FROM sync_records WHERE notebook_id=? AND table_name='nodes' AND json_extract(row_json,'$.kind')='note' AND json_extract(row_json,'$.deleted_at') IS NULL AND record_key>? ORDER BY record_key LIMIT 101",
      )
        .bind(book, after)
        .all()
    ).results;
    return reply({
      notes: rows
        .slice(0, 100)
        .map((r) => ({ ...JSON.parse(r.row_json), version: r.version })),
      cursor: rows.length > 100 ? rows[99].record_key : null,
    });
  }
  const noteId = id || crypto.randomUUID(),
    key = JSON.stringify([noteId]);
  const rows = (
    await env.DB.prepare(
      "SELECT * FROM sync_records WHERE notebook_id=? AND record_key=? AND table_name IN ('nodes','notes') AND row_json IS NOT NULL",
    )
      .bind(book, key)
      .all()
  ).results;
  const node = rows.find((r) => r.table_name === "nodes"),
    note = rows.find((r) => r.table_name === "notes");
  const nodeData = node ? JSON.parse(node.row_json) : null,
    noteData = note ? JSON.parse(note.row_json) : null;
  const tag = `"${node?.version || 0}:${note?.version || 0}"`;
  if (id && request.method === "GET") {
    if (!node || !note || nodeData.deleted_at !== null)
      return reply({ error: "NOT_FOUND" }, 404);
    const head = noteData.head_revision_id
      ? await env.DB.prepare(
          "SELECT row_json FROM sync_records WHERE notebook_id=? AND table_name='note_revisions' AND record_key=? AND row_json IS NOT NULL",
        )
          .bind(book, JSON.stringify([noteData.head_revision_id]))
          .first()
      : null;
    const response = reply({
      node: nodeData,
      note: noteData,
      body: head ? JSON.parse(head.row_json).body : null,
    });
    response.headers.set("ETag", tag);
    return response;
  }
  if (
    (!id && request.method === "POST") ||
    (id && ["PATCH", "DELETE"].includes(request.method))
  ) {
    if (id && (!node || !note)) return reply({ error: "NOT_FOUND" }, 404);
    if (id && !request.headers.has("If-Match"))
      return reply({ error: "RECORD_VERSION_REQUIRED" }, 428);
    if (id && request.headers.get("If-Match") !== tag)
      return reply({ error: "SYNC_CONFLICT" }, 409);
    const input = request.method === "DELETE" ? {} : await json(request);
    if (
      Object.keys(input).some(
        (k) => !["title", "body", "parentId", "sortKey"].includes(k),
      )
    )
      fail("NOTE_FIELDS");
    if (
      input.title !== undefined &&
      (typeof input.title !== "string" ||
        !input.title.trim() ||
        input.title.length > 240)
    )
      fail("NOTE_TITLE");
    if (input.body !== undefined && typeof input.body !== "string")
      fail("NOTE_BODY");
    if (
      input.parentId !== undefined &&
      input.parentId !== null &&
      !uuid.test(input.parentId)
    )
      fail("NOTE_PARENT");
    if (input.sortKey !== undefined && !Number.isSafeInteger(input.sortKey))
      fail("NOTE_SORT");
    if (
      noteData &&
      noteData.note_type !== "markdown" &&
      input.body !== undefined
    )
      fail("NOTE_TYPE");
    const now = Date.now();
    const nextNode = nodeData || {
      id: noteId,
      parent_id: null,
      kind: "note",
      title: "Untitled",
      sort_key: 0,
      revision: 0,
      created_at: now,
      updated_at: now,
      deleted_at: null,
      deleted_by: null,
    };
    const nextNote = noteData || {
      node_id: noteId,
      note_type: "markdown",
      head_revision_id: null,
      primary_resource_id: null,
      source_uri: null,
    };
    if (input.title !== undefined) nextNode.title = input.title.trim();
    if (input.parentId !== undefined) nextNode.parent_id = input.parentId;
    if (input.sortKey !== undefined) nextNode.sort_key = input.sortKey;
    nextNode.revision++;
    nextNode.updated_at = now;
    if (request.method === "DELETE") {
      nextNode.deleted_at = now;
      nextNode.deleted_by = crypto.randomUUID();
    }
    const mutations = [];
    if (!id || input.body !== undefined) {
      const revision = crypto.randomUUID();
      nextNote.head_revision_id = revision;
      mutations.push({
        table: "note_revisions",
        key: JSON.stringify([revision]),
        baseVersion: 0,
        row: {
          id: revision,
          note_id: noteId,
          body: input.body ?? "",
          created_at: now,
          actor: "user",
        },
      });
      const ids = new Set(resourceIds(input.body ?? ""));
      if (nextNote.primary_resource_id) ids.add(nextNote.primary_resource_id);
      if (ids.size > 20) fail("NOTE_RESOURCE_BUDGET");
      for (const resourceId of ids) {
        const resource = await env.DB.prepare(
          "SELECT row_json FROM sync_records WHERE notebook_id=? AND table_name='resources' AND record_key=? AND row_json IS NOT NULL",
        )
          .bind(book, JSON.stringify([resourceId]))
          .first();
        if (!resource) fail("NOTE_RESOURCE_MISSING", 409);
        mutations.push({
          table: "revision_resources",
          key: JSON.stringify([revision, resourceId]),
          baseVersion: 0,
          row: {
            revision_id: revision,
            resource_id: resourceId,
            asset_hash: JSON.parse(resource.row_json).asset_hash,
          },
        });
      }
    }
    mutations.push(
      { table: "nodes", key, baseVersion: node?.version || 0, row: nextNode },
      { table: "notes", key, baseVersion: note?.version || 0, row: nextNote },
    );
    const committed = await writeRecords(env, book, mutations);
    if (committed.status !== 200) return committed;
    return reply({ id: noteId }, id ? 200 : 201);
  }
  return reply({ error: "METHOD_NOT_ALLOWED" }, 405);
}

export async function syncRoutes(
  request: Request,
  env: WorkerEnv,
): Promise<Response | null> {
  const url = new URL(request.url);
  try {
    if (url.pathname === "/v1/notebooks" && request.method === "GET") {
      const after = url.searchParams.get("after") || "";
      const rows = (
        await env.DB.prepare(
          "SELECT notebook_id,row_json FROM sync_records WHERE table_name='notebook_meta' AND row_json IS NOT NULL AND notebook_id>? ORDER BY notebook_id LIMIT 101",
        )
          .bind(after)
          .all()
      ).results;
      return reply({
        notebooks: rows.slice(0, 100).map((r) => JSON.parse(r.row_json)),
        cursor: rows.length > 100 ? rows[99].notebook_id : null,
      });
    }
    const match = url.pathname.match(/^\/v1\/notebooks\/([^/]+)(.*)$/);
    if (!match) return null;
    const [, book, tail] = match;
    if (!uuid.test(book)) fail("NOTEBOOK_IDENTITY");
    if (tail === "/changes" && request.method === "GET") {
      const after = Number(url.searchParams.get("after") || 0);
      const maximum = await env.DB.prepare(
        "SELECT COALESCE(MAX(seq),0) AS seq FROM sync_changes WHERE notebook_id=?",
      )
        .bind(book)
        .first();
      const until = Number(url.searchParams.get("until") ?? maximum!.seq);
      if (
        !Number.isSafeInteger(after) ||
        !Number.isSafeInteger(until) ||
        after < 0 ||
        until < after ||
        until > maximum!.seq
      )
        fail("SYNC_CURSOR");
      const rows = (
        await env.DB.prepare(
          "SELECT * FROM sync_changes WHERE notebook_id=? AND seq>? AND seq<=? ORDER BY seq LIMIT 21",
        )
          .bind(book, after, until)
          .all()
      ).results;
      // Limit bytes as well as row count; a single large note must still fit the response budget.
      let bytes = 0;
      const page = [];
      for (const row of rows.slice(0, 20)) {
        const n = encoder.encode(row.row_json || "null").length;
        if (page.length && bytes + n > 2 * 1024 ** 2) break;
        page.push(row);
        bytes += n;
      }
      const more = rows.length > page.length;
      return reply({
        changes: page.map(record),
        cursor: more ? page.at(-1)!.seq : until,
        until,
        more,
      });
    }
    const noteResponse = await noteRoutes(request, env, book, tail, url);
    if (noteResponse) return noteResponse;
    const route = tail.match(
      /^\/sync\/([0-9a-f-]{36})(?:\/(mutations|commit))?$/,
    );
    if (route) {
      const [, id, operation] = route;
      await state(env, book);
      if (!operation && request.method === "POST") {
        const body = await json(request);
        if (
          !Number.isSafeInteger(body.count) ||
          body.count < 0 ||
          body.count > 100000
        )
          fail("SYNC_BUDGET");
        await env.DB.prepare(
          "INSERT OR IGNORE INTO sync_runs(notebook_id,id,count) VALUES(?,?,?)",
        )
          .bind(book, id, body.count)
          .run();
        const run = await env.DB.prepare(
          "SELECT count,status FROM sync_runs WHERE notebook_id=? AND id=?",
        )
          .bind(book, id)
          .first();
        if (run!.count !== body.count) fail("IDEMPOTENCY_CONFLICT", 409);
        return reply(run);
      }
      if (!operation && request.method === "DELETE") {
        await env.DB.batch([
          env.DB.prepare(
            "DELETE FROM sync_mutations WHERE notebook_id=? AND run_id=? AND EXISTS(SELECT 1 FROM sync_runs WHERE notebook_id=? AND id=? AND status='staging')",
          ).bind(book, id, book, id),
          env.DB.prepare(
            "DELETE FROM sync_runs WHERE notebook_id=? AND id=? AND status='staging'",
          ).bind(book, id),
        ]);
        return reply({ ok: true });
      }
      if (operation === "mutations" && request.method === "PUT") {
        const body = await json(request);
        if (!Array.isArray(body.mutations) || body.mutations.length > 100)
          fail("SYNC_BUDGET");
        const run = await env.DB.prepare(
          "SELECT * FROM sync_runs WHERE notebook_id=? AND id=?",
        )
          .bind(book, id)
          .first();
        if (!run || run.status !== "staging") fail("SYNC_RUN_CLOSED", 409);
        const statements: WorkerStatement[] = [];
        for (const m of body.mutations) {
          validateRecord(book, m.table, m.key, m.row);
          if (
            !Number.isSafeInteger(m.position) ||
            m.position < 0 ||
            m.position >= run.count ||
            !Number.isSafeInteger(m.baseVersion) ||
            m.baseVersion < 0
          )
            fail("SYNC_MUTATION_INVALID");
          statements.push(
            env.DB.prepare(
              "INSERT INTO sync_mutations SELECT ?,?,?,?,?,?,? WHERE EXISTS(SELECT 1 FROM sync_runs WHERE notebook_id=? AND id=? AND status='staging') ON CONFLICT(notebook_id,run_id,position) DO UPDATE SET table_name=excluded.table_name,record_key=excluded.record_key,base_version=excluded.base_version,row_json=excluded.row_json",
            ).bind(
              book,
              id,
              m.position,
              m.table,
              m.key,
              m.baseVersion,
              m.row === null ? null : canonical(m.row),
              book,
              id,
            ),
          );
        }
        if (statements.length) await env.DB.batch(statements);
        return reply({ staged: statements.length });
      }
      if (operation === "commit" && request.method === "POST")
        return await commit(env, book, id);
    }
    const asset = tail.match(
      /^\/assets\/([a-f0-9]{64})(?:\/multipart(?:\/([^/]+)(?:\/(\d+))?)?)?$/,
    );
    if (asset && ["PUT", "POST", "DELETE"].includes(request.method)) {
      const size = Number(url.searchParams.get("size"));
      if (!Number.isSafeInteger(size) || size < 0 || size > 20 * 1024 ** 3)
        fail("ASSET_SIZE");
      await state(env, book);
      let result: any;
      if (tail.includes("/multipart"))
        result = await multipart(
          request,
          env.BUCKET,
          `objects/${book}/${asset[1]}`,
          `staging/${book}/sync/${asset[1]}`,
          { hash: asset[1], size },
          asset[2] ? decodeURIComponent(asset[2]) : undefined,
          asset[3] ? Number(asset[3]) : undefined,
          uploadSessions(env, book, "sync"),
        );
      else {
        if (size > 20 * 1024 ** 2 || request.method !== "PUT")
          fail("ASSET_MULTIPART_REQUIRED");
        const bytes = new Uint8Array(await request.arrayBuffer());
        const actual = Array.from(
          new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
          (b) => b.toString(16).padStart(2, "0"),
        ).join("");
        if (bytes.length !== size || actual !== asset[1]) fail("ASSET_HASH");
        await env.BUCKET.put(`objects/${book}/${asset[1]}`, bytes);
        result = { verified: true };
      }
      if (result.verified) {
        const id = crypto.randomUUID();
        await env.DB.batch([
          gate(env, book, id, "1=1", []),
          env.DB.prepare(
            "INSERT INTO asset_catalog VALUES(?,?,?,1) ON CONFLICT(notebook_id,hash) DO UPDATE SET size=excluded.size,verified=1",
          ).bind(book, asset[1], size),
          env.DB.prepare(
            "UPDATE notebook_state SET revision=revision+1 WHERE notebook_id=?",
          ).bind(book),
          env.DB.prepare("DELETE FROM transaction_guard WHERE id=?").bind(id),
        ]);
      }
      return reply(result);
    }
    if (asset && request.method === "HEAD") {
      const readable = await readableAsset(env, book, asset[1]);
      const object =
        readable?.verified &&
        (await env.BUCKET.head(`objects/${book}/${asset[1]}`));
      return new Response(null, {
        status: object ? 200 : 404,
        headers: object ? { "Content-Length": String(object.size) } : {},
      });
    }
    const item = tail.match(/^\/records\/([^/]+)(?:\/(.+))?$/);
    if (item?.[2] && ["PUT", "DELETE"].includes(request.method)) {
      const body = await json(request);
      return await writeRecords(env, book, [
        {
          table: item[1],
          key: decodeURIComponent(item[2]),
          baseVersion: body.baseVersion,
          row: request.method === "DELETE" ? null : body.row,
        },
      ]);
    }
    if (item && request.method === "GET") {
      const table = item[1];
      if (!recordTables.includes(table)) fail("RECORD_TABLE");
      const key = item[2] ? decodeURIComponent(item[2]) : null;
      if (key) {
        const row = await env.DB.prepare(
          "SELECT * FROM sync_records WHERE notebook_id=? AND table_name=? AND record_key=? AND row_json IS NOT NULL",
        )
          .bind(book, table, key)
          .first();
        return row ? reply(record(row)) : reply({ error: "NOT_FOUND" }, 404);
      }
      const after = url.searchParams.get("after") || "";
      const rows = (
        await env.DB.prepare(
          "SELECT * FROM sync_records WHERE notebook_id=? AND table_name=? AND row_json IS NOT NULL AND record_key>? ORDER BY record_key LIMIT 3",
        )
          .bind(book, table, after)
          .all()
      ).results;
      return reply({
        records: rows.slice(0, 2).map(record),
        cursor: rows.length > 2 ? rows[1].record_key : null,
      });
    }
    return null;
  } catch (e: any) {
    return reply({ error: e.message || "SYNC_FAILED" }, e.status || 400);
  }
}

export async function readableAsset(
  env: WorkerEnv,
  book: string,
  hash: string,
) {
  return env.DB.prepare(
    "SELECT c.verified,c.size FROM asset_catalog c WHERE c.notebook_id=? AND c.hash=? AND EXISTS(SELECT 1 FROM sync_records r WHERE r.notebook_id=c.notebook_id AND r.table_name='assets' AND r.record_key=json_array(c.hash) AND r.row_json IS NOT NULL)",
  )
    .bind(book, hash)
    .first();
}
