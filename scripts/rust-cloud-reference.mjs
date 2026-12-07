import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const flags = process.argv.slice(2);
if (flags.some((flag) => flag !== "--real-cloud"))
  throw Error("Supported option: --real-cloud");
if (!flags.includes("--real-cloud")) {
  await import("./test-record-sync.mjs");
} else {
  const endpoint = process.env.ANYNOTE_CF_ENDPOINT,
    token = process.env.ANYNOTE_CF_TOKEN;
  if (!endpoint || !token)
    throw Error(
      "Missing cloud configuration: ANYNOTE_CF_ENDPOINT and ANYNOTE_CF_TOKEN",
    );
  const url = new URL(endpoint);
  if (
    url.protocol !== "https:" ||
    url.username ||
    url.password ||
    url.search ||
    url.hash
  )
    throw Error(
      "Cloud endpoint must be HTTPS without credentials or query parameters",
    );
  mkdirSync("tmp/cloud-acceptance", { recursive: true });
  const root = mkdtempSync(resolve("tmp/cloud-acceptance/sync-"));
  const connection = {
    id: randomUUID(),
    name: "Sync acceptance",
    endpoint,
    allowInsecure: false,
  };
  let sequence = 0;
  const rust = (device, operation, extra = {}) => {
    const input = join(root, `input-${sequence++}.json`);
    writeFileSync(
      input,
      JSON.stringify({
        root: join(root, device, "state"),
        dataRoot: join(root, device, "data"),
        connection,
        operation,
        ...extra,
      }),
      { mode: 0o600 },
    );
    const child = spawnSync(
      resolve("target/debug/examples/cloud_probe"),
      [input],
      {
        encoding: "utf8",
        timeout: 120000,
        env: { ...process.env, ANYNOTE_TEST_CLOUD_TOKEN: token },
      },
    );
    assert.equal(child.status, 0, "Rust sync process failed");
    const value = JSON.parse(child.stdout);
    assert.ok(!value.error, `Sync rejected: ${value.error}`);
    return value.ok;
  };
  const fixture = rust("a", "init");
  const { notebook, note } = fixture;
  assert.equal(rust("a", "sync", { notebook }), true);
  assert.equal(rust("b", "sync-download", { notebook }), true);
  const path = `${endpoint}/v1/notebooks/${notebook}/notes/${note}`;
  const current = await fetch(path, {
    headers: { Authorization: `Bearer ${token}` },
    redirect: "error",
    signal: AbortSignal.timeout(30000),
  });
  assert.equal(current.status, 200);
  const updated = await fetch(path, {
    method: "PATCH",
    headers: {
      Authorization: `Bearer ${token}`,
      "If-Match": current.headers.get("etag"),
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ body: "Updated in cloud" }),
    redirect: "error",
    signal: AbortSignal.timeout(30000),
  });
  assert.equal(updated.status, 200);
  assert.equal(rust("a", "sync", { notebook }), true);
  assert.equal(rust("b", "sync", { notebook }), true);
  writeFileSync(
    join(root, "result.json"),
    JSON.stringify(
      {
        notebook,
        note,
        status: "passed",
        checks: [
          "publish",
          "discover",
          "cloud edit",
          "bidirectional convergence",
        ],
      },
      null,
      2,
    ),
  );
  console.log(
    `PASS real cloud sync; isolated notebook ${notebook}; evidence ${root}`,
  );
}
