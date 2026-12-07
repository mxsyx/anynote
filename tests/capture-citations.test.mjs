import { test } from "vitest";
import assert from "node:assert/strict";
import { readableCitations } from "../packages/capture/dist/markdown.js";
import { conversationMarkdown } from "../packages/capture/dist/chatgpt.js";

const citation =
  '\uE200genui\uE202{"citation":{"refs":["turn722387365search3","turn908270671search14","turn722387365search7"]}}\uE201';

test("filters genui citations while preserving prose and Markdown links", () => {
  const body =
    "**Tianyi Cui 是崔添翼。** GitHub 账号是 [`tianyicui`](https://github.com/tianyicui)。";
  assert.equal(readableCitations(`${body}${citation}`), body);
  assert.equal(readableCitations(`前${citation}中${citation}后`), "前中后");
  assert.equal(
    readableCitations(
      '前\uE200genui\uE202{\n  "citation": {\n    "refs": []\n  }\n}\uE201后',
    ),
    "前后",
  );
});

test("preserves literal citations in inline, fenced and indented code", () => {
  const body = [
    `\`${citation}\``,
    "",
    "```text",
    citation,
    "```",
    "",
    `    ${citation}`,
    "",
    `正文${citation}`,
  ].join("\n");
  assert.equal(readableCitations(body), body.slice(0, -citation.length));
});

test("retains existing citation fallback and leaves other components untouched", () => {
  assert.equal(
    readableCitations(
      '旧引用\uE200cite\uE202turn1search0\uE201和<Cite refs={["turn2search0"]} />',
    ),
    "旧引用（引用来源见原对话）和（引用来源见原对话）",
  );
  const body =
    '\uE200image_group\uE202{"query":["mountains"]}\uE201\uE200genui\uE202{"chart":{}}\uE201';
  assert.equal(readableCitations(body), body);
});

test("conversation capture filters assistant citations and preserves user text", () => {
  const result = conversationMarkdown({
    id: "citations",
    title: "引用",
    currentNode: "answer",
    incomplete: false,
    nodes: [
      {
        id: "question",
        parent: null,
        message: { role: "user", text: `解释这个标记：${citation}` },
      },
      {
        id: "answer",
        parent: "question",
        message: {
          role: "assistant",
          text: `GitHub 账号是 [tianyicui](https://github.com/tianyicui)。${citation}`,
        },
      },
    ],
  });
  assert.equal(
    result.body,
    `## 用户\n\n解释这个标记：${citation}\n\n---\n\n## ChatGPT\n\nGitHub 账号是 [tianyicui](https://github.com/tianyicui)。`,
  );
  assert.deepEqual(result.missing, []);
});
