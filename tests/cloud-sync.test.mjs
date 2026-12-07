import { test } from "vitest";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import worker from "../apps/cloudflare-sync/dist/src/index.js";
import { D1, R2 } from "./helpers/cloud-adapters.mjs";

function service() {
  const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "test-token" };
  const send = (path, method = "GET", body, headers = {}) =>
    worker.fetch(
      new Request(`https://sync.test${path}`, {
        method,
        headers: { authorization: "Bearer test-token", ...headers },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      env,
    );
  return { env, send };
}
const meta = (book) => ({
  id: book,
  name: "Book",
  icon: "❦",
  cover_color: "#583a29",
  schema_version: 5,
  content_seq: 0,
  created_at: 1,
});
async function initialize(send, book) {
  const response = await send(
    `/v1/notebooks/${book}/records/notebook_meta/${encodeURIComponent(JSON.stringify([book]))}`,
    "PUT",
    { baseVersion: 0, row: meta(book) },
  );
  assert.equal(response.status, 200, await response.text());
}
async function read(send, book, note) {
  const response = await send(`/v1/notebooks/${book}/notes/${note}`);
  assert.equal(response.status, 200, await response.clone().text());
  return { value: await response.json(), tag: response.headers.get("etag") };
}

test("D1 note CRUD, ETag conflicts, incremental pagination and tombstones; R2 contains no note data", async () => {
  const { env, send } = service(),
    book = randomUUID();
  await initialize(send, book);
  const created = await send(`/v1/notebooks/${book}/notes`, "POST", {
    title: "First",
    body: "Hello 世界",
  });
  assert.equal(created.status, 201, await created.clone().text());
  const { id } = await created.json();
  const first = await read(send, book, id);
  assert.equal(first.value.body, "Hello 世界");
  const second = await send(
    `/v1/notebooks/${book}/notes/${id}`,
    "PATCH",
    { body: "Updated" },
    { "If-Match": first.tag },
  );
  assert.equal(second.status, 200, await second.text());
  const stale = await send(
    `/v1/notebooks/${book}/notes/${id}`,
    "PATCH",
    { title: "Lost update" },
    { "If-Match": first.tag },
  );
  assert.equal(stale.status, 409);
  assert.equal((await read(send, book, id)).value.node.title, "First");
  const version = await read(send, book, id);
  assert.equal(
    (
      await send(`/v1/notebooks/${book}/notes/${id}`, "DELETE", undefined, {
        "If-Match": version.tag,
      })
    ).status,
    200,
  );
  assert.equal((await send(`/v1/notebooks/${book}/notes/${id}`)).status, 404);
  const changes = await (await send(`/v1/notebooks/${book}/changes`)).json();
  assert.ok(
    changes.changes.some(
      (r) => r.table === "nodes" && r.row.deleted_at !== null,
    ),
  );
  assert.ok(
    env.DB.db
      .prepare(
        "SELECT count(*) AS n FROM sync_records WHERE table_name='note_revisions'",
      )
      .get().n === 2,
  );
  assert.equal(env.BUCKET.objects.size, 0);
  const list = await (await send(`/v1/notebooks/${book}/notes`)).json();
  assert.equal(list.notes.length, 0);
});

test("sync publication is atomic, validates references, rejects cycles and retries without duplicate changes", async () => {
  const { env, send } = service(),
    book = randomUUID();
  await initialize(send, book);
  const node = randomUUID(),
    run = randomUUID(),
    base = `/v1/notebooks/${book}/sync/${run}`;
  const row = {
    id: node,
    parent_id: null,
    kind: "folder",
    title: "Folder",
    sort_key: 0,
    revision: 1,
    created_at: 1,
    updated_at: 1,
    deleted_at: null,
    deleted_by: null,
  };
  assert.equal((await send(base, "POST", { count: 2 })).status, 200);
  await send(`${base}/mutations`, "PUT", {
    mutations: [
      {
        position: 0,
        table: "nodes",
        key: JSON.stringify([node]),
        baseVersion: 0,
        row,
      },
    ],
  });
  assert.equal((await send(`${base}/commit`, "POST")).status, 409);
  assert.equal(
    env.DB.db
      .prepare(
        "SELECT count(*) AS n FROM sync_records WHERE table_name='nodes'",
      )
      .get().n,
    0,
  );
  const body = {
    position: 1,
    table: "notebook_meta",
    key: JSON.stringify([book]),
    baseVersion: 1,
    row: { ...meta(book), name: "Renamed" },
  };
  await send(`${base}/mutations`, "PUT", { mutations: [body] });
  const committed = await send(`${base}/commit`, "POST");
  assert.equal(committed.status, 200, await committed.text());
  const count = env.DB.db
    .prepare("SELECT count(*) AS n FROM sync_changes")
    .get().n;
  assert.equal((await send(`${base}/commit`, "POST")).status, 200);
  assert.equal(
    env.DB.db.prepare("SELECT count(*) AS n FROM sync_changes").get().n,
    count,
  );
  const key = encodeURIComponent(JSON.stringify([node]));
  const cycle = await send(
    `/v1/notebooks/${book}/records/nodes/${key}`,
    "PUT",
    { baseVersion: 1, row: { ...row, parent_id: node } },
  );
  assert.equal(cycle.status, 409);
  const missing = await send(
    `/v1/notebooks/${book}/records/nodes/${key}`,
    "PUT",
    { baseVersion: 1, row: { ...row, parent_id: randomUUID() } },
  );
  assert.equal(missing.status, 409);
  const original = await (
    await send(`/v1/notebooks/${book}/records/nodes/${key}`)
  ).json();
  assert.equal(original.row.parent_id, null);
  const deleted = await send(
    `/v1/notebooks/${book}/records/nodes/${key}`,
    "DELETE",
    { baseVersion: 1 },
  );
  assert.equal(deleted.status, 200, await deleted.text());
  const changes = await (await send(`/v1/notebooks/${book}/changes`)).json();
  assert.ok(
    changes.changes.some(
      (c) => c.key === JSON.stringify([node]) && c.row === null,
    ),
  );
});

test("sync record scope and validation reject SQL names, forged identities and unauthenticated access", async () => {
  const { send } = service(),
    book = randomUUID();
  await initialize(send, book);
  const path = `/v1/notebooks/${book}/records/notebook_meta/${encodeURIComponent(JSON.stringify([book]))}`;
  assert.equal(
    (await send(path, "PUT", { baseVersion: 1, row: meta(randomUUID()) }))
      .status,
    400,
  );
  assert.equal((await send(path, "PUT", { row: meta(book) })).status, 428);
  assert.equal(
    (await send(path, "GET", undefined, { authorization: "Bearer invalid" }))
      .status,
    401,
  );
  assert.equal(
    (await send(`/v1/notebooks/${book}/records/sqlite_master`)).status,
    400,
  );
});

test("single migration creates only the final sync schema with service-wide capture credentials", async () => {
  const { readFile, readdir } = await import("node:fs/promises");
  const directory = new URL(
    "../apps/cloudflare-sync/migrations/",
    import.meta.url,
  );
  assert.deepEqual(
    (await readdir(directory)).filter((name) => name.endsWith(".sql")).sort(),
    ["0001.sql"],
  );
  const sql = await readFile(new URL("0001.sql", directory), "utf8");
  assert.doesNotMatch(sql, /ALTER TABLE|INSERT INTO|UPDATE|DROP TABLE/i);
  const db = new D1();
  assert.deepEqual(
    db.db
      .prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
      )
      .all()
      .map((row) => row.name),
    [
      "asset_catalog",
      "capture_devices",
      "capture_objects",
      "capture_pairings",
      "captures",
      "data_objects",
      "multipart_sessions",
      "notebook_state",
      "sync_changes",
      "sync_mutations",
      "sync_records",
      "sync_runs",
      "transaction_guard",
    ],
  );
  assert.deepEqual(
    db.db
      .prepare("PRAGMA table_info(notebook_state)")
      .all()
      .map((row) => row.name),
    ["notebook_id", "revision"],
  );
  for (const table of ["capture_devices", "capture_pairings"]) {
    const columns = db.db
      .prepare(`PRAGMA table_info(${table})`)
      .all()
      .map((row) => row.name);
    assert.ok(!columns.includes("notebook_id"));
    assert.ok(!columns.includes("lineage_id"));
  }
  const captureColumns = db.db
    .prepare("PRAGMA table_info(captures)")
    .all()
    .map((row) => row.name);
  for (const column of ["writer_id", "writer_epoch", "backed_up_generation"])
    assert.ok(!captureColumns.includes(column));
});
