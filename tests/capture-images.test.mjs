import { test } from "vitest";
import assert from "node:assert/strict";
import { convertComponents } from "../packages/capture/dist/chatgpt-components.js";
import { conversationMarkdown } from "../packages/capture/dist/chatgpt.js";
import { group, imageGroupToken } from "./fixtures/chatgpt-components.mjs";

const images = (name) => ({
  images: [{ url: `https://example.com/${name}.png`, alt: name }],
  incomplete: false,
});

test("image group tokens become Markdown using rendered images", () => {
  const result = convertComponents(imageGroupToken, [images("projection")]);
  assert.equal(
    result.body.trim(),
    "![projection](<https://example.com/projection.png>)",
  );
  assert.deepEqual(result.missing, []);
});

test("mixed image group formats preserve their original image order", () => {
  const result = convertComponents(`${imageGroupToken}\n\n${group}`, [
    images("first"),
    images("second"),
  ]);
  assert.deepEqual(result.body.match(/!\[[^\n]+/g), [
    "![first](<https://example.com/first.png>)",
    "![second](<https://example.com/second.png>)",
  ]);
  assert.deepEqual(result.missing, []);
});

test("missing or mismatched images produce readable feedback without internal tokens", () => {
  for (const groups of [[], [images("first"), images("second")]]) {
    const result = convertComponents(imageGroupToken, groups);
    const reason = groups.length
      ? "正文包含 1 个图片组，页面识别到 2 个，无法确定对应关系。"
      : "正文包含 1 个图片组，但未从这条消息的页面区域读取到图片组。";
    assert.equal(result.body.trim(), `> 图片组未完整解析：${reason}`);
    assert.equal(result.missing.length, 1);
    assert.equal(result.missing[0].reason, reason);
    assert.doesNotMatch(result.body, /image_group|query|[\uE200-\uE202]/);
  }
});

test("distinguishes unavailable URLs from partial image capture without exposing URLs", () => {
  const invalid = convertComponents(imageGroupToken, [
    {
      images: [{ url: "blob:private-image", alt: "图片" }],
      incomplete: true,
    },
  ]);
  assert.equal(
    invalid.missing[0].reason,
    "已定位图片组，但未取得可用的图片地址。",
  );
  assert.doesNotMatch(invalid.body, /blob:private-image/);
  const partial = convertComponents(imageGroupToken, [
    { ...images("saved"), incomplete: true },
  ]);
  assert.equal(
    partial.missing[0].reason,
    "部分图片地址不可用，已保留能够读取的图片。",
  );
  assert.match(partial.body, /!\[saved\]/);
});

test("image tokens in code examples stay literal and do not consume image groups", () => {
  const code = `\`${imageGroupToken}\`\n\n\`\`\`text\n${group}\n\`\`\``;
  const result = convertComponents(`${code}\n\n${imageGroupToken}`, [
    images("actual"),
  ]);
  assert.ok(result.body.startsWith(code));
  assert.ok(
    result.body.endsWith("![actual](<https://example.com/actual.png>)\n\n"),
  );
  assert.deepEqual(result.missing, []);
});

test("conversation capture converts image tokens inside cards", () => {
  const result = conversationMarkdown({
    id: "images",
    title: "向量",
    currentNode: "answer",
    incomplete: false,
    nodes: [
      {
        id: "answer",
        parent: null,
        message: {
          role: "assistant",
          text: `<box>${imageGroupToken}</box>`,
          imageGroups: [images("projection")],
        },
      },
    ],
  });
  assert.match(result.body, /data-anynote-card/);
  assert.ok(
    result.body.includes("![projection](<https://example.com/projection.png>)"),
  );
  assert.doesNotMatch(result.body, /image_group|[\uE200-\uE202]/);
  assert.deepEqual(result.missing, []);
});
