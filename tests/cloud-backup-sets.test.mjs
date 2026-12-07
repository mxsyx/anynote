import { test } from "vitest";
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import worker from "../apps/cloudflare-backup/dist/src/index.js";
import { D1, R2 } from "./helpers/cloud-adapters.mjs";

test("manual backup identity survives commit and discovery across notebook pages", async () => {
  const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "test-token" };
  const send = (path, method = "GET", body) =>
    worker.fetch(
      new Request(`https://backup.test${path}`, {
        method,
        headers: { authorization: "Bearer test-token" },
        body:
          body === undefined
            ? undefined
            : typeof body === "string" || Buffer.isBuffer(body)
              ? body
              : JSON.stringify(body),
      }),
      env,
    );
  const caps = await (await send("/v1/capabilities")).json();
  assert.ok(caps.capabilities.includes("backup-sets-v1"));
  const set = {
    id: randomUUID(),
    createdAt: "2026-12-06T10:00:00.000Z",
    notebooks: Array.from({ length: 12 }, randomUUID),
  };
  const device = randomUUID();
  for (const notebook of set.notebooks) {
    const bytes = Buffer.from(
      JSON.stringify({
        table: "notebook_meta",
        key: JSON.stringify([notebook]),
        row: {
          id: notebook,
          name: "Notebook",
          icon: "❦",
          cover_color: "#583a29",
          schema_version: 5,
          content_seq: 0,
          created_at: 1,
        },
      }),
    );
    const sha256 = createHash("sha256").update(bytes).digest("hex");
    const manifest = {
      format: "anynote.records",
      protocolVersion: 1,
      schemaVersion: 5,
      notebookId: notebook,
      sourceNotebookId: notebook,
      notebookName: "Notebook",
      snapshotSeq: 1,
      createdAt: set.createdAt,
      generationId: randomUUID(),
      lineageId: randomUUID(),
      deviceId: device,
      expectedHead: "",
      writerEpoch: 1,
      assets: [],
      backupSet: set,
      database: {
        size: bytes.length,
        sha256,
        records: [
          {
            table: "notebook_meta",
            key: JSON.stringify([notebook]),
            sha256,
            size: bytes.length,
          },
        ],
      },
    };
    const base = `/v1/notebooks/${notebook}/backup`;
    const invalid = await send(`${base}/plan`, "POST", {
      ...manifest,
      backupSet: { ...set, notebooks: [notebook, notebook] },
    });
    assert.equal(invalid.status, 400);
    const plan = await send(`${base}/plan`, "POST", manifest);
    assert.equal(plan.status, 200, await plan.text());
    assert.equal(
      (
        await send(
          `${base}/${manifest.generationId}/objects/${sha256}`,
          "PUT",
          bytes,
        )
      ).status,
      200,
    );
    const commit = await send(
      `${base}/${manifest.generationId}/commit`,
      "POST",
      { expectedHead: "", writerEpoch: 1 },
    );
    assert.equal(commit.status, 200, await commit.text());
  }
  assert.equal(
    env.BUCKET.objects.size,
    0,
    "record backups and manifests must remain in D1",
  );
  assert.ok(
    env.DB.db.prepare("SELECT count(*) AS n FROM data_objects").get().n > 0,
  );
  let cursor = null;
  const backups = [];
  let pages = 0;
  do {
    const page = await (
      await send(
        `/v1/backups${cursor ? `?cursor=${encodeURIComponent(cursor)}` : ""}`,
      )
    ).json();
    assert.deepEqual(page.warnings, []);
    backups.push(...page.backups);
    cursor = page.cursor;
    pages++;
  } while (cursor);
  assert.equal(pages, 2);
  assert.equal(backups.length, 12);
  for (const backup of backups) assert.deepEqual(backup.backupSet, set);
  assert.deepEqual(
    new Set(backups.map((b) => b.notebookId)),
    new Set(set.notebooks),
  );
});
