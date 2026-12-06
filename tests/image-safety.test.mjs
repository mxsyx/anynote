import { test } from "vitest";
import assert from "node:assert/strict";
import {
  imageBudgetError,
  imageMime,
  imageSize,
} from "../packages/protocol/src/image-safety.js";

const png = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aF1cAAAAASUVORK5CYII=",
  "base64",
);

/** Build a minimal WebP with a VP8X chunk carrying the given dimensions. */
function webp(width, height) {
  const bytes = Buffer.alloc(30);
  bytes.write("RIFF", 0);
  bytes.writeUInt32LE(22, 4);
  bytes.write("WEBP", 8);
  bytes.write("VP8X", 12);
  bytes.writeUInt32LE(10, 16);
  bytes[24] = (width - 1) & 0xff;
  bytes[25] = ((width - 1) >> 8) & 0xff;
  bytes[26] = ((width - 1) >> 16) & 0xff;
  bytes[27] = (height - 1) & 0xff;
  bytes[28] = ((height - 1) >> 8) & 0xff;
  bytes[29] = ((height - 1) >> 16) & 0xff;
  return bytes;
}

test("sniffs image types and reads intrinsic dimensions without decoding", () => {
  assert.equal(imageMime(png), "image/png");
  assert.deepEqual(imageSize(png), { width: 1, height: 1 });
  assert.deepEqual(imageSize(webp(800, 600)), { width: 800, height: 600 });
  const svg = Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 240"></svg>',
  );
  assert.equal(imageMime(svg), "image/svg+xml");
  assert.deepEqual(imageSize(svg), { width: 320, height: 240 });
});

test("rejects raster images over the pixel and edge budget", () => {
  const huge = Buffer.from(png);
  huge.writeUInt32BE(20_000, 16);
  huge.writeUInt32BE(20_000, 20);
  assert.match(imageBudgetError(huge, "image/png"), /边长/);
  const wide = Buffer.from(png);
  wide.writeUInt32BE(40_000, 16);
  wide.writeUInt32BE(100, 20);
  assert.match(imageBudgetError(wide, "image/png"), /边长/);
  const dense = Buffer.from(png);
  dense.writeUInt32BE(8000, 16);
  dense.writeUInt32BE(8000, 20);
  assert.match(imageBudgetError(dense, "image/png"), /像素/);
  assert.equal(imageBudgetError(png, "image/png"), null);
  // SVG is vector data and is not limited by the raster budget.
  assert.equal(
    imageBudgetError(
      Buffer.from('<svg width="99999" height="99999"></svg>'),
      "image/svg+xml",
    ),
    null,
  );
});
