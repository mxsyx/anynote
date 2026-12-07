import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { randomUUID } from "node:crypto";
import { cpSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { resolve, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import worker from "../apps/cloudflare-backup/dist/src/index.js";
import { D1, R2 } from "../tests/helpers/cloud-adapters.mjs";

mkdirSync("tmp/tests/record-sync", { recursive: true });
const root = mkdtempSync(resolve("tmp/tests/record-sync/run-"));
const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "record-sync-test" };
let loseCommit = false;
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
async function run(device, operation = "sync") {
  const input = join(root, `input-${sequence++}.json`);
  writeFileSync(
    input,
    JSON.stringify({
      operation,
      root: join(root, device, "state"),
      dataRoot: join(root, device, "data"),
      notebook,
      connection,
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
  assert.equal((await run("b")).error, "SYNC_CONFLICT");
  assert.equal(readTitle("b"), "B conflict");
  assert.equal(readTitle("a"), "A conflict");
  // Converge the conflicting record explicitly, then verify cloud CRUD reaches both replicas.
  {
    const db = database("b");
    const row = JSON.parse(
      env.DB.db
        .prepare(
          "SELECT row_json FROM sync_records WHERE notebook_id=? AND table_name='nodes' AND record_key=?",
        )
        .get(notebook, JSON.stringify([note])).row_json,
    );
    db.prepare(
      "UPDATE nodes SET title=?,revision=?,updated_at=? WHERE id=?",
    ).run(row.title, row.revision, row.updated_at, note);
    db.close();
  }
  assert.deepEqual(await run("b"), { ok: true });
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
  assert.ok(
    [...env.BUCKET.objects.keys()].every((key) =>
      key.startsWith(`objects/${notebook}/`),
    ),
  );
  assert.ok(env.BUCKET.objects.size > 0, "attachment transfer is covered");
  console.log(
    "PASS two Rust replicas: initial discovery, bidirectional updates, unchanged deduplication, lost response with later edits, conflicts, cloud CRUD, deletion and attachment transfer",
  );
} finally {
  server.close();
  await once(server, "close");
}
