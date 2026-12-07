import { test } from "vitest";
import assert from "node:assert/strict";
import { normalizeMathDelimiters } from "../packages/capture/dist/markdown.js";
import { conversationMarkdown } from "../packages/capture/dist/chatgpt.js";

const formula = String.raw`\mathbf{a} \cdot \mathbf{b} = |\mathbf{a}| |\mathbf{b}| \cos\theta`;

test("captured bold formula lines become a dollar-delimited display block", () => {
  const captured = String.raw`**\\[**
**${formula}**
**\\]**`;
  assert.equal(normalizeMathDelimiters(captured), `$$\n${formula}\n$$`);
  assert.equal(
    normalizeMathDelimiters(String.raw`**\[${formula}\]**`),
    `$$\n${formula}\n$$`,
  );
});

test("normalizes inline and multiline TeX while preserving commands and line breaks", () => {
  assert.equal(
    normalizeMathDelimiters(
      String.raw`向量 \(\mathbf{a}\) 与 \\(\mathbf{b}\\)。`,
    ),
    String.raw`向量 $\mathbf{a}$ 与 $\mathbf{b}$。`,
  );
  const matrix = String.raw`\begin{matrix}a & b \\ c & d\end{matrix}`;
  assert.equal(
    normalizeMathDelimiters(`前文 \\[\n${matrix}\n\\] 后文`),
    `前文 \n\n$$\n${matrix}\n$$\n\n 后文`,
  );
});

test("leaves code examples, dollar math and incomplete delimiters untouched", () => {
  const source = [
    "代码 `\\(x\\)` 和 `\\[y\\]`",
    "```latex",
    String.raw`\[x\]`,
    "```",
    "    \\(indented\\)",
    "",
    "$x$ and $$y$$",
    String.raw`未闭合 \[z 和 \(w`,
  ].join("\n");
  assert.equal(normalizeMathDelimiters(source), source);
});

test("conversation capture normalizes formulas for both public roles", () => {
  const converted = conversationMarkdown({
    id: "math",
    title: "向量",
    currentNode: "answer",
    incomplete: false,
    nodes: [
      {
        id: "question",
        parent: null,
        message: { role: "user", text: String.raw`解释 \(a\)` },
      },
      {
        id: "answer",
        parent: "question",
        message: { role: "assistant", text: `\\[\n${formula}\n\\]` },
      },
    ],
  });
  assert.equal(
    converted.body,
    `## 用户\n\n解释 $a$\n\n---\n\n## ChatGPT\n\n$$\n${formula}\n$$`,
  );
  assert.deepEqual(converted.missing, []);
});
