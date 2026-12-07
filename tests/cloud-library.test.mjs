import { test, vi } from "vitest";
import assert from "node:assert/strict";
import { randomUUID, createHash } from "node:crypto";
import worker from "../apps/cloudflare-sync/dist/src/index.js";
import { D1, R2 } from "./helpers/cloud-adapters.mjs";
import { libraryNoteSchema } from "../packages/protocol/dist/cloud-capture.js";

test("device credentials last 365 days and the device list excludes expired credentials", async () => {
  const now = 1800000000000;
  const clock = vi.spyOn(Date, "now").mockReturnValue(now);
  const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "test" };
  const send = (path, method = "GET", body, token = "test") =>
    worker.fetch(
      new Request("https://sync.test" + path, {
        method,
        headers: { authorization: `Bearer ${token}` },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      env,
    );
  try {
    const pairing = await (await send("/v1/pairings", "POST", {})).json();
    const device = await (
      await send("/v1/pairings/redeem", "POST", { code: pairing.code }, "none")
    ).json();
    assert.equal(device.expiresAt, now + 365 * 86400000);
    const list = async () => (await send("/v1/devices")).json();
    assert.deepEqual(
      (await list()).map((entry) => entry.id),
      [device.deviceId],
    );
    clock.mockReturnValue(device.expiresAt - 1);
    assert.equal((await list()).length, 1);
    assert.equal(
      (await send("/v1/library/notebooks", "GET", undefined, device.token))
        .status,
      200,
    );
    clock.mockReturnValue(device.expiresAt);
    assert.deepEqual(await list(), []);
    assert.equal(
      (await send("/v1/library/notebooks", "GET", undefined, device.token))
        .status,
      401,
    );
    clock.mockReturnValue(device.expiresAt + 1);
    assert.deepEqual(await list(), []);
  } finally {
    clock.mockRestore();
  }
});

test("paired devices browse and capture across notebooks while retaining credential and ownership checks", async () => {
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
  const pair = async () => {
    const response = await send("/v1/pairings", "POST", {});
    assert.equal(response.status, 200);
    const pairing = await response.json();
    const redeemed = await send(
      "/v1/pairings/redeem",
      "POST",
      { code: pairing.code },
      "none",
    );
    assert.equal(redeemed.status, 200);
    assert.equal(
      (
        await send(
          "/v1/pairings/redeem",
          "POST",
          { code: pairing.code },
          "none",
        )
      ).status,
      401,
    );
    return redeemed.json();
  };
  const device = await pair();
  assert.ok(device.token);
  assert.deepEqual(
    await (
      await send("/v1/library/notebooks", "GET", undefined, device.token)
    ).json(),
    [],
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
  assert.equal(
    (await send(`${base}/tree`, "GET", undefined, device.token)).status,
    200,
  );
  const other = randomUUID();
  env.DB.db
    .prepare("INSERT INTO sync_records VALUES(?, 'notebook_meta', ?, 1, ?)")
    .run(
      other,
      JSON.stringify([other]),
      JSON.stringify({ id: other, name: "Other" }),
    );
  const otherNote = await (
    await send(`/v1/notebooks/${other}/notes`, "POST", {
      title: "Other note",
      body: "Second notebook",
    })
  ).json();
  const books = await (
    await send("/v1/library/notebooks", "GET", undefined, device.token)
  ).json();
  assert.deepEqual(
    new Set(books.map((book) => book.notebookId)),
    new Set([book, other]),
  );
  for (const [notebook, noteId] of [
    [book, id],
    [other, otherNote.id],
  ]) {
    const library = `/v1/library/${notebook}/${notebook}/${notebook}`;
    assert.equal(
      (await send(`${library}/tree`, "GET", undefined, device.token)).status,
      200,
    );
    assert.equal(
      (await send(`${library}/notes/${noteId}`, "GET", undefined, device.token))
        .status,
      200,
    );
    const captureId = randomUUID();
    const manifest = {
      format: "anynote.capture",
      version: 1,
      captureId,
      title: "Capture",
      source: {
        kind: "selection",
        url: "https://example.com/",
        capturedAt: new Date().toISOString(),
      },
      body: {
        path: "content.md",
        sha256: createHash("sha256").update("Captured").digest("hex"),
        size: 8,
      },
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
    assert.equal(planned.status, 200, await planned.clone().text());
    const inbox = await (
      await send(
        `/v1/captures?notebookId=${notebook}`,
        "GET",
        undefined,
        device.token,
      )
    ).json();
    assert.deepEqual(
      inbox.map((entry) => entry.id),
      [captureId],
    );
    assert.equal(inbox[0].notebookId, notebook);
    const stranger = await pair();
    assert.equal(
      (
        await send(
          `/v1/captures/${captureId}/status`,
          "GET",
          undefined,
          stranger.token,
        )
      ).status,
      404,
    );
    assert.equal(
      (
        await send(
          `/v1/captures/${captureId}/status`,
          "GET",
          undefined,
          device.token,
        )
      ).status,
      200,
    );
  }
  for (const [path, method, body] of [
    ["/v1/devices", "GET", undefined],
    ["/v1/pairings", "POST", {}],
  ]) {
    assert.equal((await send(path, method, body, device.token)).status, 403);
  }
  assert.equal(
    (await send("/v1/library/notebooks", "GET", undefined, "invalid")).status,
    401,
  );
  const expired = await pair();
  env.DB.db
    .prepare("UPDATE capture_devices SET expires_at=0 WHERE id=?")
    .run(expired.deviceId);
  assert.equal(
    (await send("/v1/library/notebooks", "GET", undefined, expired.token))
      .status,
    401,
  );
  assert.equal(
    (await send(`/v1/devices/${device.deviceId}`, "DELETE")).status,
    200,
  );
  assert.equal(
    (await send(`${base}/tree`, "GET", undefined, device.token)).status,
    401,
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
