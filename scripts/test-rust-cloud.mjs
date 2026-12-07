import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
test("real-cloud acceptance requires explicit credentials without printing secrets", () => {
  const token = "test-private-token";
  const result = spawnSync(
    process.execPath,
    ["scripts/rust-cloud-reference.mjs", "--real-cloud"],
    {
      encoding: "utf8",
      env: { ...process.env, ANYNOTE_CF_ENDPOINT: "", ANYNOTE_CF_TOKEN: token },
    },
  );
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Missing cloud configuration/);
  assert.ok(!(result.stdout + result.stderr).includes(token));
});
test("obsolete backup acceptance modes are rejected before network access", () => {
  const result = spawnSync(
    process.execPath,
    ["scripts/rust-cloud-reference.mjs", "--aging"],
    { encoding: "utf8" },
  );
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Supported option/);
});
