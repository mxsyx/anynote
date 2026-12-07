// @vitest-environment jsdom
import { test } from "vitest";
import assert from "node:assert/strict";
import { discoverBlockMedia } from "../packages/importer/dist/discovery.js";
import { draft } from "../apps/browser-extension/src/convert.js";

test("media discovery reports video and provider frames as unsupported while retaining audio", () => {
  const root = document.createElement("div");
  root.innerHTML =
    '<video src="movie.mp4"></video><iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe><audio src="recording.mp3"></audio>';
  const media = discoverBlockMedia(root, "https://example.com/article");
  assert.deepEqual(
    media.map((item) => item.kind),
    ["unsupported", "unsupported", "audio"],
  );
  assert.equal(media[0].source, "https://example.com/movie.mp4");
  assert.ok(media[0].reason);
  assert.ok(media[1].reason);
});

test("selection capture keeps video as a link without scheduling a download", () => {
  const result = draft({
    id: "selection",
    title: "Media",
    kind: "selection",
    url: "https://example.com/article",
    capturedAt: "2026-12-07T00:00:00.000Z",
    html: '<p>正文</p><video src="movie.mp4" title="Recording"></video><audio src="recording.mp3"></audio><img src="picture.png">',
  });
  assert.match(result.body, /https:\/\/example\.com\/movie\.mp4/);
  assert.equal(result.missing.length, 1);
  assert.deepEqual(result.media.map((item) => item.kind).sort(), [
    "audio",
    "image",
  ]);
  assert.ok(result.media.every((item) => !item.url.endsWith("movie.mp4")));
});
