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
    assert.equal(
      result.body.trim(),
      "> 图片组未完整解析，请在原对话加载图片后重新采集。",
    );
    assert.equal(result.missing.length, 1);
    assert.doesNotMatch(result.body, /image_group|query|[\uE200-\uE202]/);
  }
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
