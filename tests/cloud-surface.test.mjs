import { test } from "vitest";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import worker from "../apps/cloudflare-backup/dist/src/index.js";
import { D1, R2 } from "./helpers/cloud-adapters.mjs";
test("cloud exposes sync without independent backup or writer operations", async () => {
  const env = { DB: new D1(), BUCKET: new R2(), APP_TOKEN: "test" };
  const send = (path, method = "GET") =>
    worker.fetch(
      new Request("https://sync.test" + path, {
        method,
        headers: { authorization: "Bearer test" },
      }),
      env,
    );
  const caps = await (await send("/v1/capabilities")).json();
  assert.ok(caps.capabilities.includes("record-sync-v1"));
  assert.ok(caps.capabilities.includes("browse-sync-v1"));
  assert.ok(
    !caps.capabilities.some((cap) => /backup|writer|retention/.test(cap)),
  );
  for (const [path, method] of [
    ["/v1/backups", "GET"],
    [`/v1/notebooks/${randomUUID()}/backup/plan`, "POST"],
    [`/v1/notebooks/${randomUUID()}/writer`, "GET"],
  ])
    assert.equal((await send(path, method)).status, 404);
});
