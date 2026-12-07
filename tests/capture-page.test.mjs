// @vitest-environment jsdom
import { afterEach, beforeEach, test, vi } from "vitest";
import assert from "node:assert/strict";
import { Blob } from "node:buffer";
import { readFileSync } from "node:fs";
import { readChatGPT } from "../apps/browser-extension/src/chatgpt-page.js";
import { conversationMarkdown } from "../packages/capture/dist/chatgpt.js";
import { imageGroupToken } from "./fixtures/chatgpt-components.mjs";

const webImages = readFileSync(
  "tests/fixtures/chatgpt-web-images.html",
  "utf8",
);
let answer;

beforeEach(() => {
  answer = imageGroupToken;
  vi.stubGlobal("Blob", Blob);
  vi.stubGlobal(
    "location",
    new URL("https://chatgpt.com/g/project/c/fixture-conversation"),
  );
  vi.stubGlobal("fetch", async (path) =>
    Response.json(
      path === "/api/auth/session"
        ? { accessToken: "fixture-session" }
        : {
            title: "向量",
            current_node: "answer",
            mapping: {
              answer: {
                parent: null,
                message: {
                  author: { role: "assistant" },
                  content: { parts: [answer] },
                },
              },
            },
          },
    ),
  );
});

afterEach(() => {
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

function render(html) {
  document.body.innerHTML = `<main><div data-message-id="answer"><div class="markdown">${html}</div></div></main>`;
}

test("captures the three image URLs from the supplied ChatGPT gallery HTML", async () => {
  render(webImages);
  const data = await readChatGPT();
  const groups = data.nodes[0].message.imageGroups;
  assert.equal(data.id, "fixture-conversation");
  assert.equal(groups.length, 1);
  assert.deepEqual(
    groups[0].images.map((image) => image.url),
    [
      "https://mechanicsmap.psu.edu/websites/A1_vector_math/A1-4_crossproduct/images/righthand.png",
      "https://chortle.ccsu.edu/vectorlessons/vch12/parallelogramArea.gif",
      "https://www.sharetechnote.com/image/EngMath_Matrix_CrossProduct_01.png",
    ],
  );
  const converted = conversationMarkdown(data);
  assert.equal(converted.body.match(/!\[/g).length, 3);
  assert.doesNotMatch(converted.body, /图片组未完整解析|image_group/);
  assert.deepEqual(converted.missing, []);
});

test("keeps separate galleries inside a shared Markdown container in source order", async () => {
  answer = `${imageGroupToken}\n\n${imageGroupToken}`;
  render(
    `${webImages}<p>第二组</p><div><div class="group/search-image"><img src="https://example.com/second.png"></div></div>`,
  );
  const data = await readChatGPT();
  assert.deepEqual(
    data.nodes[0].message.imageGroups.map((group) => group.images.length),
    [3, 1],
  );
  const converted = conversationMarkdown(data);
  assert.equal(converted.body.match(/!\[/g).length, 4);
  assert.deepEqual(converted.missing, []);
});

test("excludes ordinary images and retains currentSrc without duplicate selector matches", async () => {
  render(
    '<img src="https://example.com/avatar.png"><div class="group/generated-image-preview"><img src="https://example.com/generated.png"></div><div><div data-web-image-tile="true" class="group/search-image"><button><img id="target" src="https://example.com/thumbnail.png"></button></div></div>',
  );
  Object.defineProperty(document.getElementById("target"), "currentSrc", {
    value: "https://example.com/selected.png",
  });
  const data = await readChatGPT();
  assert.deepEqual(data.nodes[0].message.imageGroups, [
    {
      images: [{ url: "https://example.com/selected.png", alt: "对话图片" }],
      incomplete: false,
    },
  ]);
});

test("keeps invalid image groups in position so later images cannot shift to the wrong token", async () => {
  answer = `${imageGroupToken}\n\n${imageGroupToken}`;
  render(
    '<div><div data-web-image-tile="true"><img src="blob:unavailable"></div></div><div><div data-web-image-tile="true"><img src="https://example.com/second.png"></div></div>',
  );
  const data = await readChatGPT();
  const groups = data.nodes[0].message.imageGroups;
  assert.equal(groups.length, 2);
  assert.deepEqual(groups[0], { images: [], incomplete: true });
  const converted = conversationMarkdown(data);
  assert.equal(converted.missing.length, 1);
  assert.ok(
    converted.body.indexOf("图片组未完整解析") <
      converted.body.indexOf("https://example.com/second.png"),
  );
});
