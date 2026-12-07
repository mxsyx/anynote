import { test } from "vitest";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import worker from "../apps/cloudflare-backup/dist/src/index.js";
import { D1, R2 } from "./helpers/cloud-adapters.mjs";
import { libraryNoteSchema } from "../packages/protocol/dist/cloud-capture.js";

test("library reads synchronized notes, hides deleted ancestors and scopes paired devices", async () => {
  const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "test" },
    book = randomUUID();
  const send = (path, method = "GET", body, token = "test", headers = {}) =>
    worker.fetch(
      new Request("https://sync.test" + path, {
        method,
        headers: { authorization: `Bearer ${token}`, ...headers },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      env,
    );
  assert.equal(
    (
      await send(
        `/v1/notebooks/${book}/records/notebook_meta/${encodeURIComponent(JSON.stringify([book]))}`,
        "PUT",
        {
          baseVersion: 0,
          row: {
            id: book,
            name: "Synced",
            icon: "",
            cover_color: "",
            schema_version: 5,
            content_seq: 0,
            created_at: 1,
          },
        },
      )
    ).status,
    200,
  );
  const created = await send(`/v1/notebooks/${book}/notes`, "POST", {
    title: "Current",
    body: "Live content",
  });
  assert.equal(created.status, 201);
  const { id } = await created.json();
  const library = await (await send("/v1/library/notebooks")).json();
  assert.equal(library[0].name, "Synced");
  const base = `/v1/library/${book}/${book}/${book}`;
  const noteResponse = await send(`${base}/notes/${id}`);
  assert.equal(noteResponse.status, 200, await noteResponse.clone().text());
  let note = libraryNoteSchema.parse(await noteResponse.json());
  assert.equal(note.body, "Live content");
  const first = await send(`/v1/notebooks/${book}/notes/${id}`);
  assert.equal(
    (
      await send(
        `/v1/notebooks/${book}/notes/${id}`,
        "PATCH",
        { body: "Updated without backup" },
        "test",
        { "If-Match": first.headers.get("etag") },
      )
    ).status,
    200,
  );
  note = libraryNoteSchema.parse(
    await (await send(`${base}/notes/${id}`)).json(),
  );
  assert.equal(note.body, "Updated without backup");
  const pairing = await (
    await send("/v1/pairings", "POST", { notebookId: book, lineageId: book })
  ).json();
  const device = await (
    await send("/v1/pairings/redeem", "POST", { code: pairing.code }, "none")
  ).json();
  assert.ok(device.token);
  assert.equal(
    (await send(`${base}/tree`, "GET", undefined, device.token)).status,
    200,
  );
  const other = randomUUID();
  assert.equal(
    (
      await send(
        `/v1/library/${other}/${other}/${other}/tree`,
        "GET",
        undefined,
        device.token,
      )
    ).status,
    403,
  );
  assert.equal(
    (
      await send(
        `/v1/notebooks/${book}/records/nodes`,
        "GET",
        undefined,
        device.token,
      )
    ).status,
    401,
  );
  // A deleted folder hides its otherwise live children in both directory and note views.
  const folder = randomUUID();
  const db = env.DB.db;
  db.prepare("INSERT INTO sync_records VALUES(?, 'nodes', ?, 1, ?)").run(
    book,
    JSON.stringify([folder]),
    JSON.stringify({
      id: folder,
      parent_id: null,
      kind: "folder",
      title: "Trash",
      deleted_at: 1,
      sort_key: "a",
    }),
  );
  const row = JSON.parse(
    db
      .prepare(
        "SELECT row_json FROM sync_records WHERE notebook_id=? AND table_name='nodes' AND record_key=?",
      )
      .get(book, JSON.stringify([id])).row_json,
  );
  row.parent_id = folder;
  db.prepare(
    "UPDATE sync_records SET row_json=? WHERE notebook_id=? AND table_name='nodes' AND record_key=?",
  ).run(JSON.stringify(row), book, JSON.stringify([id]));
  assert.deepEqual((await (await send(`${base}/tree`)).json()).nodes, []);
  assert.equal((await send(`${base}/notes/${id}`)).status, 404);
});
