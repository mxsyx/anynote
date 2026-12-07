import { afterEach, test, vi } from "vitest";
import assert from "node:assert/strict";
import { unzipSync } from "fflate";
import { downloadMedia } from "../apps/browser-extension/src/media.js";
import { saveAsset } from "../apps/browser-extension/src/store.js";
import { sha256 } from "../packages/capture/dist/format.js";
import { writeCapture } from "../packages/capture/dist/archive.js";

vi.mock("../apps/browser-extension/src/store.js", () => ({
  saveAsset: vi.fn(),
}));
const gif = Buffer.from(
  "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
  "base64",
);
const item = {
  url: "https://example.com/diagram.gif",
  name: "图解",
  kind: "image",
};
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

test("downloads GIF by content and exports its original bytes and MIME", async () => {
  vi.stubGlobal(
    "fetch",
    async () =>
      new Response(gif, {
        headers: { "content-type": "application/octet-stream" },
      }),
  );
  const asset = await downloadMedia(item, new AbortController().signal);
  assert.equal(asset.mime, "image/gif");
  assert.equal(asset.path, `assets/${await sha256(gif)}.gif`);
  assert.equal(asset.size, gif.length);
  const [path, blob] = saveAsset.mock.calls[0];
  assert.equal(path, asset.path);
  assert.equal(blob.type, "image/gif");
  const stored = new Uint8Array(await blob.arrayBuffer());
  assert.deepEqual(Buffer.from(stored), gif);
  const body = `![图解](${asset.path})`,
    bodyBytes = new TextEncoder().encode(body),
    chunks = [];
  await writeCapture(
    {
      body,
      manifest: {
        format: "anynote.capture",
        version: 1,
        captureId: "10000000-0000-4000-8000-000000000007",
        title: "GIF",
        source: {
          kind: "selection",
          url: "https://example.com/article",
          capturedAt: "2026-12-07T00:00:00.000Z",
        },
        body: {
          path: "content.md",
          size: bodyBytes.length,
          sha256: await sha256(bodyBytes),
        },
        assets: [asset],
        missing: [],
        complete: true,
      },
    },
    async function* () {
      yield stored;
    },
    async (chunk) => {
      chunks.push(chunk);
    },
  );
  const zip = unzipSync(Buffer.concat(chunks));
  assert.deepEqual(Buffer.from(zip[asset.path]), gif);
  assert.equal(
    JSON.parse(new TextDecoder().decode(zip["manifest.json"])).assets[0].mime,
    "image/gif",
  );
});

test("rejects invalid and oversized GIFs before storing them", async () => {
  const oversized = Buffer.from(gif);
  oversized.writeUInt16LE(20_000, 6);
  for (const [bytes, error] of [
    [gif.subarray(0, 10), /图片格式/],
    [oversized, /边长/],
    [Buffer.from("<html>login</html>"), /图片格式/],
  ]) {
    vi.stubGlobal(
      "fetch",
      async () =>
        new Response(bytes, { headers: { "content-type": "image/gif" } }),
    );
    await assert.rejects(
      downloadMedia(item, new AbortController().signal),
      error,
    );
  }
  assert.equal(saveAsset.mock.calls.length, 0);
});
