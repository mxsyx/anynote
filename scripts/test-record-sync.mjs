import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { randomUUID, createHash } from "node:crypto";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  writeFileSync,
  readdirSync,
} from "node:fs";
import { resolve, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import worker from "../apps/cloudflare-sync/dist/src/index.js";
import { D1, R2 } from "../tests/helpers/cloud-adapters.mjs";

mkdirSync("tmp/tests/record-sync", { recursive: true });
const root = mkdtempSync(resolve("tmp/tests/record-sync/run-"));
const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "record-sync-test" };
let loseCommit = false;
let supportsPurge = true;
const server = createServer(async (req, res) => {
  try {
    const parts = [];
    for await (const part of req) parts.push(part);
    const body = Buffer.concat(parts);
    const result = await worker.fetch(
      new Request(`https://local.test${req.url}`, {
        method: req.method,
        headers: req.headers,
        body: body.length ? body : undefined,
      }),
      env,
    );
    if (!supportsPurge && req.url === "/v1/capabilities") {
      const value = await result.json();
      value.capabilities = value.capabilities.filter(
        (c) => c !== "record-purge-v1",
      );
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify(value));
      return;
    }
    if (
      loseCommit &&
      req.url.endsWith("/commit") &&
      req.url.includes("/sync/") &&
      result.status === 200
    ) {
      loseCommit = false;
      res.writeHead(503);
      res.end(JSON.stringify({ error: "INJECTED_RESPONSE_LOSS" }));
      return;
    }
    res.writeHead(result.status, Object.fromEntries(result.headers));
    res.end(Buffer.from(await result.arrayBuffer()));
  } catch (error) {
    res.writeHead(500);
    res.end(JSON.stringify({ error: String(error) }));
  }
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const connection = {
  id: randomUUID(),
  name: "Test",
  endpoint: `http://127.0.0.1:${server.address().port}`,
  allowInsecure: true,
};
let sequence = 0;
async function run(device, operation = "sync", extra = {}) {
  const input = join(root, `input-${sequence++}.json`);
  writeFileSync(
    input,
    JSON.stringify({
      operation,
      root: join(root, device, "state"),
      dataRoot: join(root, device, "data"),
      notebook,
      connection,
      ...extra,
    }),
  );
  const child = spawn(resolve("target/debug/examples/cloud_probe"), [input], {
    env: { ...process.env, ANYNOTE_TEST_CLOUD_TOKEN: env.APP_TOKEN },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stdout = "",
    stderr = "";
  child.stdout.on("data", (b) => (stdout += b));
  child.stderr.on("data", (b) => (stderr += b));
  const [code] = await once(child, "exit");
  assert.equal(code, 0, stderr);
  return JSON.parse(stdout);
}
const corpus = resolve("tests/fixtures/rust-migration/corpus/notebook");
const source = new DatabaseSync(join(corpus, "notebook.sqlite"), {
  readOnly: true,
});
const notebook = source.prepare("SELECT id FROM notebook_meta").get().id;
const note = source
  .prepare("SELECT node_id FROM notes WHERE note_type='markdown' LIMIT 1")
  .get().node_id;
source.close();
for (const device of ["a", "b"])
  mkdirSync(join(root, device, "data"), { recursive: true });
cpSync(corpus, join(root, "a", "data", notebook), { recursive: true });
const database = (device) =>
  new DatabaseSync(join(root, device, "data", notebook, "notebook.sqlite"));
function title(device, title) {
  const db = database(device);
  db.prepare(
    "UPDATE nodes SET title=?,revision=revision+1,updated_at=updated_at+1 WHERE id=?",
  ).run(title, note);
  db.close();
}
function readTitle(device) {
  const db = database(device);
  const result = db
    .prepare("SELECT title FROM nodes WHERE id=?")
    .get(note).title;
  db.close();
  return result;
}
try {
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b", "sync-download"), { ok: true });
  assert.equal(readTitle("a"), readTitle("b"));
  const before = env.DB.db
    .prepare("SELECT count(*) AS n FROM sync_changes")
    .get().n;
  assert.deepEqual(await run("a"), { ok: true });
  assert.equal(
    env.DB.db.prepare("SELECT count(*) AS n FROM sync_changes").get().n,
    before,
    "unchanged sync must not write records",
  );
  title("a", "From device A");
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  assert.equal(readTitle("b"), "From device A");
  title("b", "From device B");
  assert.deepEqual(await run("b"), { ok: true });
  assert.deepEqual(await run("a"), { ok: true });
  assert.equal(readTitle("a"), "From device B");
  title("a", "Lost response");
  loseCommit = true;
  assert.equal((await run("a")).error, "HTTP_503");
  title("a", "Edited after interruption");
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  assert.equal(readTitle("b"), "Edited after interruption");
  title("a", "A conflict");
  title("b", "B conflict");
  assert.deepEqual(await run("a"), { ok: true });
  let conflict = (await run("b")).ok.conflict;
  assert.ok(conflict.plan);
  assert.equal(readTitle("b"), "B conflict");
  assert.equal(readTitle("a"), "A conflict");
  // A stale decision must not overwrite an edit made after the prompt.
  title("b", "B newer conflict");
  assert.equal(
    (
      await run("b", "sync-resolve", {
        plan: conflict.plan,
        resolution: "use_cloud",
      })
    ).error,
    "SYNC_PLAN_CHANGED",
  );
  conflict = (await run("b")).ok.conflict;
  assert.deepEqual(
    await run("b", "sync-resolve", {
      plan: conflict.plan,
      resolution: "use_cloud",
    }),
    { ok: true },
  );
  assert.equal(readTitle("b"), "A conflict");
  for (const resolution of ["keep_local", "keep_both"]) {
    title("a", "Cloud " + resolution);
    title("b", "Local " + resolution);
    assert.deepEqual(await run("a"), { ok: true });
    conflict = (await run("b")).ok.conflict;
    assert.deepEqual(
      await run("b", "sync-resolve", { plan: conflict.plan, resolution }),
      { ok: true },
    );
    assert.deepEqual(await run("a"), { ok: true });
    assert.equal(
      readTitle("b"),
      (resolution === "keep_local" ? "Local " : "Cloud ") + resolution,
    );
    assert.equal(readTitle("a"), readTitle("b"));
    if (resolution === "keep_both") {
      const copies = readdirSync(join(root, "b", "data")).filter(
        (id) => /^[0-9a-f-]{36}$/.test(id) && id !== notebook,
      );
      assert.equal(copies.length, 1);
      const db = new DatabaseSync(
        join(root, "b", "data", copies[0], "notebook.sqlite"),
      );
      assert.equal(
        db.prepare("SELECT title FROM nodes WHERE id=?").get(note).title,
        "Local keep_both",
      );
      db.close();
      assert.deepEqual(await run("b", "sync", { notebook: copies[0] }), {
        ok: true,
      });
      assert.deepEqual(
        await run("a", "sync-download", { notebook: copies[0] }),
        { ok: true },
      );
      assert.equal(
        (await run("b", "sync-resolve", { plan: conflict.plan, resolution }))
          .error,
        "SYNC_PLAN_CHANGED",
      );
      assert.equal(
        readdirSync(join(root, "b", "data")).filter((id) =>
          /^[0-9a-f-]{36}$/.test(id),
        ).length,
        2,
      );
    }
  }
  // Real note saves include revision bodies and head pointers, not only titles.
  for (const resolution of ["keep_local", "use_cloud", "keep_both"]) {
    assert.deepEqual(
      await run("a", "edit", { note, body: "Cloud body " + resolution }),
      { ok: true },
    );
    assert.deepEqual(
      await run("b", "edit", { note, body: "Local body " + resolution }),
      { ok: true },
    );
    assert.deepEqual(await run("a"), { ok: true });
    const plan = (await run("b")).ok.conflict.plan;
    if (resolution === "use_cloud") loseCommit = true;
    const resolved = await run("b", "sync-resolve", { plan, resolution });
    if (resolution === "use_cloud") {
      assert.equal(resolved.error, "HTTP_503");
      assert.deepEqual(
        await run("b"),
        { ok: true },
        "retry must retain the accepted cloud version after a lost response",
      );
    } else assert.deepEqual(resolved, { ok: true });
    assert.deepEqual(await run("a"), { ok: true });
    for (const device of ["a", "b"]) {
      const db = database(device);
      assert.equal(
        db
          .prepare(
            "SELECT r.body FROM notes n JOIN note_revisions r ON r.id=n.head_revision_id WHERE n.node_id=?",
          )
          .get(note).body,
        (resolution === "keep_local" ? "Local body " : "Cloud body ") +
          resolution,
      );
      db.close();
    }
  }
  const path = `/v1/notebooks/${notebook}/notes/${note}`;
  const current = await worker.fetch(
    new Request("https://local.test" + path, {
      headers: { authorization: "Bearer " + env.APP_TOKEN },
    }),
    env,
  );
  assert.equal(current.status, 200);
  const patched = await worker.fetch(
    new Request("https://local.test" + path, {
      method: "PATCH",
      headers: {
        authorization: "Bearer " + env.APP_TOKEN,
        "If-Match": current.headers.get("etag"),
      },
      body: JSON.stringify({ body: "Cloud body" }),
    }),
    env,
  );
  assert.equal(patched.status, 200, await patched.text());
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  {
    const db = database("b");
    assert.equal(
      db
        .prepare(
          "SELECT r.body FROM notes n JOIN note_revisions r ON r.id=n.head_revision_id WHERE n.node_id=?",
        )
        .get(note).body,
      "Cloud body",
    );
    db.close();
  }
  const latest = await worker.fetch(
    new Request("https://local.test" + path, {
      headers: { authorization: "Bearer " + env.APP_TOKEN },
    }),
    env,
  );
  const removed = await worker.fetch(
    new Request("https://local.test" + path, {
      method: "DELETE",
      headers: {
        authorization: "Bearer " + env.APP_TOKEN,
        "If-Match": latest.headers.get("etag"),
      },
    }),
    env,
  );
  assert.equal(removed.status, 200);
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  {
    const db = database("b");
    assert.ok(
      db.prepare("SELECT deleted_at FROM nodes WHERE id=?").get(note)
        .deleted_at,
    );
    db.close();
  }
  const send = async (path, method = "GET", body, token = env.APP_TOKEN) =>
    worker.fetch(
      new Request("https://local.test" + path, {
        method,
        headers: { Authorization: `Bearer ${token}` },
        body:
          body === undefined
            ? undefined
            : body instanceof Uint8Array
              ? body
              : JSON.stringify(body),
      }),
      env,
    );
  const pairing = await (await send("/v1/pairings", "POST", {})).json();
  const device = await (
    await send("/v1/pairings/redeem", "POST", { code: pairing.code }, "none")
  ).json();
  const content = Buffer.from("Captured through sync"),
    captureId = randomUUID();
  const hash = createHash("sha256").update(content).digest("hex");
  const manifest = {
    format: "anynote.capture",
    version: 1,
    captureId,
    title: "Sync capture",
    source: {
      kind: "selection",
      url: "https://example.com/",
      capturedAt: new Date().toISOString(),
    },
    body: { path: "content.md", sha256: hash, size: content.length },
    assets: [],
    missing: [],
    complete: true,
  };
  const planned = await send(
    "/v1/captures/plan",
    "POST",
    {
      manifest,
      target: {
        notebookId: notebook,
        lineageId: notebook,
        observedGenerationId: notebook,
        parentId: null,
      },
    },
    device.token,
  );
  assert.equal(planned.status, 200, await planned.text());
  assert.equal(
    (
      await send(
        `/v1/captures/${captureId}/objects/${hash}`,
        "PUT",
        content,
        device.token,
      )
    ).status,
    200,
  );
  const committed = await send(
    `/v1/captures/${captureId}/commit`,
    "POST",
    {},
    device.token,
  );
  assert.equal(committed.status, 200, await committed.text());
  assert.deepEqual(await run("a", "consume"), { ok: 1 });
  assert.equal(
    (await send(`/v1/captures/${captureId}`, "DELETE", undefined, device.token))
      .status,
    409,
    "receipt cannot be cleared before synchronization",
  );
  assert.deepEqual(await run("a"), { ok: true });
  assert.equal(
    (
      await (
        await send(
          `/v1/captures/${captureId}/status`,
          "GET",
          undefined,
          device.token,
        )
      ).json()
    ).status,
    "synced",
  );
  assert.deepEqual(await run("b"), { ok: true });
  assert.deepEqual(
    await run("b", "consume"),
    { ok: 0 },
    "another device does not import a synchronized capture twice",
  );
  const copied = database("b");
  assert.equal(
    copied
      .prepare("SELECT count(*) AS n FROM nodes WHERE title='Sync capture'")
      .get().n,
    1,
  );
  copied.close();
  assert.equal(
    (await send(`/v1/captures/${captureId}`, "DELETE", undefined, device.token))
      .status,
    200,
  );
  assert.ok(
    [...env.BUCKET.objects.keys()].every((key) =>
      /^objects\/[0-9a-f-]{36}\/[0-9a-f]{64}$/.test(key),
    ),
  );
  assert.ok(env.BUCKET.objects.size > 0, "attachment transfer is covered");
  // Permanent deletion must converge, survive lost responses, and redact the
  // historical feed as well as the current records.
  const old = database("a");
  const revisionIds = old
    .prepare("SELECT id FROM note_revisions WHERE note_id=?")
    .all(note)
    .map((r) => r.id);
  old.close();
  assert.deepEqual(await run("a", "purge", { note }), { ok: true });
  supportsPurge = false;
  assert.equal((await run("a")).error, "PURGE_UNSUPPORTED");
  supportsPurge = true;
  loseCommit = true;
  assert.equal((await run("a")).error, "HTTP_503");
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  for (const device of ["a", "b"]) {
    const db = database(device);
    assert.equal(
      db.prepare("SELECT count(*) AS n FROM nodes WHERE id=?").get(note).n,
      0,
    );
    assert.equal(
      db
        .prepare("SELECT count(*) AS n FROM note_revisions WHERE note_id=?")
        .get(note).n,
      0,
    );
    db.close();
  }
  const localHistory = database("b");
  assert.equal(
    localHistory
      .prepare("SELECT count(*) AS n FROM changes WHERE entity_id=?")
      .get(note).n,
    0,
  );
  localHistory.close();
  for (const table of ["sync_records", "sync_changes"]) {
    for (const id of revisionIds)
      assert.equal(
        env.DB.db
          .prepare(
            `SELECT count(*) AS n FROM ${table} WHERE notebook_id=? AND table_name='note_revisions' AND record_key=? AND row_json IS NOT NULL`,
          )
          .get(notebook, JSON.stringify([id])).n,
        0,
      );
  }
  assert.equal((await send(path)).status, 404);

  // Resolve both directions of delete/edit conflicts as a complete note,
  // including revisions that did not exist on the deleting replica.
  for (const deletionOnCloud of [false, true]) {
    for (const resolution of ["keep_local", "use_cloud", "keep_both"]) {
      const created = (await run("a", "init")).ok;
      const extra = { notebook: created.notebook, note: created.note };
      assert.deepEqual(await run("a", "sync", extra), { ok: true });
      assert.deepEqual(await run("b", "sync-download", extra), { ok: true });
      const deletedDevice = deletionOnCloud ? "a" : "b";
      const editedDevice = deletionOnCloud ? "b" : "a";
      assert.deepEqual(await run(deletedDevice, "trash", extra), { ok: true });
      assert.deepEqual(await run(deletedDevice, "purge", extra), { ok: true });
      assert.deepEqual(
        await run(editedDevice, "edit", { ...extra, body: "Concurrent edit" }),
        { ok: true },
      );
      assert.deepEqual(await run("a", "sync", extra), { ok: true });
      const conflict = (await run("b", "sync", extra)).ok.conflict;
      assert.ok(conflict.plan);
      assert.deepEqual(
        await run("b", "sync-resolve", {
          ...extra,
          plan: conflict.plan,
          resolution,
        }),
        { ok: true },
      );
      assert.deepEqual(await run("a", "sync", extra), { ok: true });
      const shouldDelete =
        resolution === "keep_local" ? !deletionOnCloud : deletionOnCloud;
      for (const device of ["a", "b"]) {
        const db = new DatabaseSync(
          join(root, device, "data", created.notebook, "notebook.sqlite"),
        );
        assert.equal(
          db
            .prepare("SELECT count(*) AS n FROM nodes WHERE id=?")
            .get(created.note).n,
          shouldDelete ? 0 : 1,
        );
        assert.equal(
          db
            .prepare("SELECT count(*) AS n FROM note_revisions WHERE note_id=?")
            .get(created.note).n,
          shouldDelete ? 0 : 1,
        );
        db.close();
      }
    }
  }
  const remaining = database("a");
  const roots = remaining
    .prepare("SELECT id FROM nodes WHERE parent_id IS NULL")
    .all();
  const assets = remaining
    .prepare("SELECT hash FROM assets")
    .all()
    .map((r) => r.hash);
  remaining.close();
  for (const { id } of roots)
    assert.deepEqual(await run("a", "trash", { note: id }), { ok: true });
  assert.deepEqual(await run("a", "purge"), { ok: true });
  assert.deepEqual(await run("a"), { ok: true });
  assert.deepEqual(await run("b"), { ok: true });
  const afterPurge = database("a");
  const keptAssets = new Set(
    afterPurge
      .prepare("SELECT hash FROM assets")
      .all()
      .map((r) => r.hash),
  );
  afterPurge.close();
  const removedAssets = assets.filter((hash) => !keptAssets.has(hash));
  assert.ok(
    removedAssets.length > 0,
    "the fixture contains exclusive attachments",
  );
  for (const hash of removedAssets) {
    assert.equal(
      (await send(`/v1/notebooks/${notebook}/objects/${hash}`)).status,
      404,
    );
    assert.equal(
      (await send(`/v1/notebooks/${notebook}/assets/${hash}`, "HEAD")).status,
      404,
    );
  }
  mkdirSync(join(root, "cold", "data"), { recursive: true });
  assert.deepEqual(await run("cold", "sync-download"), { ok: true });
  const cold = database("cold");
  assert.equal(cold.prepare("SELECT count(*) AS n FROM nodes").get().n, 0);
  cold.close();
  console.log(
    "PASS two Rust replicas: initial discovery, bidirectional updates, unchanged deduplication, lost response with later edits, all conflict choices, stale choices, accepted cloud response loss, capture receipts, cloud CRUD, permanent deletion, attachment revocation, cold download, deletion/edit conflicts and older-server rejection",
  );
} finally {
  server.close();
  await once(server, "close");
}
