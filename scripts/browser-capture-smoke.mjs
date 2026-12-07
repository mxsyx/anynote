import { readSelection } from "../apps/browser-extension/src/selection.js";
import { readChatGPT } from "../apps/browser-extension/src/chatgpt-page.js";
import { conversationMarkdown } from "../packages/capture/dist/chatgpt.js";
import { convertComponents } from "../packages/capture/dist/chatgpt-components.js";
import {
  flow,
  imageGroupToken,
} from "../tests/fixtures/chatgpt-components.mjs";
import { unzipSync } from "fflate";
/* global chrome */
import { chromium } from "playwright";
import { expect } from "@playwright/test";
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
  readFileSync,
  cpSync,
} from "node:fs";
import { resolve, join } from "node:path";
import assert from "node:assert/strict";

const output = resolve("tmp/browser-capture");
mkdirSync(output, { recursive: true });
const profile = mkdtempSync(join(output, "profile-")),
  extension = mkdtempSync(join(output, "extension-"));
cpSync(resolve("apps/browser-extension/dist"), extension, { recursive: true });
const manifest = JSON.parse(
  readFileSync(join(extension, "manifest.json"), "utf8"),
);
// Pregrant the automatic-download permission only in the disposable test build.
manifest.host_permissions.push("https://*/*", "http://*/*");
writeFileSync(join(extension, "manifest.json"), JSON.stringify(manifest));
const browser = await chromium.launchPersistentContext(profile, {
  headless: true,
  ignoreDefaultArgs: ["--disable-extensions"],
  channel: "chromium",
  executablePath: process.env.CAPTURE_CHROMIUM || undefined,
  args: [
    `--disable-extensions-except=${extension}`,
    `--load-extension=${extension}`,
  ],
  viewport: { width: 440, height: 980 },
});
try {
  const worker =
      browser.serviceWorkers()[0] ||
      (await browser.waitForEvent("serviceworker")),
    id = new URL(worker.url()).host;
  const page = await browser.newPage(),
    errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("worker", (w) => w.on("console", (m) => console.log(m.text())));
  page.on("console", (m) => {
    if (m.type() === "error") console.error(m.text());
  });
  await page.goto(`chrome-extension://${id}/index.html`);
  await page.evaluate(
    () =>
      new Promise((resolve, reject) => {
        const request = indexedDB.open("anynote.capture", 1);
        request.onupgradeneeded = () => {
          request.result.createObjectStore("capture.tasks", { keyPath: "id" });
          request.result.createObjectStore("capture.assets");
        };
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          const transaction = db.transaction(
            ["capture.tasks", "capture.assets"],
            "readwrite",
          );
          transaction
            .objectStore("capture.tasks")
            .put({ id: "legacy", title: "Legacy capture" });
          transaction
            .objectStore("capture.assets")
            .put(new Blob(["old media"]), "old.bin");
          transaction.oncomplete = () => {
            db.close();
            resolve();
          };
          transaction.onerror = () => reject(transaction.error);
        };
      }),
  );
  await page.reload();
  await expect(page.locator("#empty-state")).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(async () =>
        (await indexedDB.databases()).map((db) => db.name),
      ),
    )
    .toEqual([]);
  await expect(
    page.getByRole("button", { name: "设置", exact: true }),
  ).toBeVisible();
  await expect(page.locator("#settings-page")).toBeHidden();
  assert.equal(
    await page
      .locator(".brand img")
      .evaluate((img) => img.complete && img.naturalWidth > 0),
    true,
  );
  const source = await browser.newPage();
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
    "base64",
  );
  const imageResponse = (route) =>
    route.fulfill({ contentType: "image/png", body: png });
  await source.route("https://images.example.com/**", imageResponse);
  await page.route("https://images.example.com/**", imageResponse);
  await source.route("https://example.com/**", (route) =>
    route.fulfill({
      contentType: "text/html; charset=utf-8",
      body: '<title>网页采集验收</title><article><h1>浏览器采集</h1><p>保留 <strong>格式</strong> 与 <a href="/next">链接</a>。</p><pre><code class="language-js">const answer = 42;</code></pre></article>',
    }),
  );
  await source.goto("https://example.com/article");
  await source.evaluate(() => {
    const range = document.createRange();
    range.selectNodeContents(document.querySelector("article"));
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
  const selection = await source.evaluate(readSelection);
  await worker.evaluate(async (input) => {
    await chrome.storage.session.set({
      "capture.pending": { ...input, id: crypto.randomUUID() },
    });
  }, selection);
  await source.route("https://chatgpt.com/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/auth/session")
      return route.fulfill({ json: { accessToken: "fixture-session-secret" } });
    if (path.startsWith("/backend-api/conversation/")) {
      assert.equal(
        route.request().headers().authorization,
        "Bearer fixture-session-secret",
      );
      const message = (parent, role, text) => ({
        parent,
        message: { author: { role }, content: { parts: [text] } },
      });
      return route.fulfill({
        json: {
          title: "Synthetic API history",
          current_node: "other",
          mapping: {
            root: message(null, "system", "hidden instruction"),
            question: message("root", "user", "Question"),
            answer: message(
              "question",
              "assistant",
              `Selected answer\n\n${imageGroupToken}\n\n${flow}`,
            ),
            other: message("question", "assistant", "Other branch"),
          },
        },
      });
    }
    return route.fulfill({
      contentType: "text/html; charset=utf-8",
      body: '<div data-dil-message-id="answer"><div class="markdown">Selected answer<div class="my-3 gap-1 flex overflow-x-auto"><div data-web-image-tile="true" class="group/generated-image-preview"><button><img alt="Fixture image" src="https://images.example.com/fixture.png?purpose=inline"></button></div></div></div></div>',
    });
  });
  await source.goto("https://chatgpt.com/c/fixture-conversation");
  await expect(source.locator("#anynote-capture-button")).toBeVisible();
  await source.reload();
  await expect(source.locator("#anynote-capture-button")).toHaveCount(1);
  const history = await source.evaluate(readChatGPT);
  assert.equal(history.currentNode, "answer");
  assert.equal(history.nodes.find((n) => n.id === "root").message, null);
  assert.ok(!JSON.stringify(history).includes("fixture-session-secret"));
  assert.equal(
    history.nodes.find((n) => n.id === "answer").message.imageGroups[0].images
      .length,
    1,
  );
  await expect(page.locator("#title")).toHaveValue("网页采集验收");
  const body = await page.locator("#body").inputValue();
  assert.ok(body.includes("**格式**"));
  assert.ok(body.includes("https://example.com/next"));
  assert.ok(body.includes("const answer = 42"));
  const download = page.waitForEvent("download", { timeout: 8000 });
  await page.getByRole("button", { name: "导出 .anyclip" }).click();
  const file = await download.catch(async (error) => {
    console.error(await page.locator("#status").innerText(), errors);
    await page.screenshot({
      path: join(output, "failure.png"),
      fullPage: true,
    });
    throw error;
  });
  await file.saveAs(join(output, "fixture.anyclip"));
  await page.screenshot({ path: join(output, "panel.png"), fullPage: true });
  await page.setViewportSize({ width: 320, height: 900 });
  assert.equal(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
    true,
  );
  await page.screenshot({
    path: join(output, "panel-narrow.png"),
    fullPage: true,
  });
  await page.setViewportSize({ width: 440, height: 980 });
  await page.reload();
  await expect(page.locator("#empty-state")).toBeVisible();
  await worker.evaluate(async (input) => {
    await chrome.storage.session.set({
      "capture.pending": { ...input, id: crypto.randomUUID() },
    });
  }, selection);
  await expect(page.locator("#title")).toHaveValue("网页采集验收");
  await page.getByRole("button", { name: "设置", exact: true }).click();
  await expect(page.locator("#capture-page")).toBeHidden();
  await expect(page.getByRole("heading", { name: "连接云端" })).toBeVisible();
  await page.locator("#cloud-endpoint").fill("https://fixture.example.com");
  await page.screenshot({ path: join(output, "settings.png"), fullPage: true });
  await page.setViewportSize({ width: 320, height: 900 });
  assert.equal(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
    true,
  );
  await page.screenshot({
    path: join(output, "settings-narrow.png"),
    fullPage: true,
  });
  await page.setViewportSize({ width: 440, height: 980 });
  await page.getByRole("button", { name: "返回采集" }).click();
  await expect(page.locator("#title")).toHaveValue("网页采集验收");
  await expect(page.locator("#body")).toHaveValue(body);
  await page.getByRole("button", { name: "导入云端" }).click();
  await expect(page.locator("#settings-page")).toBeVisible();
  await expect(page.locator("#cloud-endpoint")).toHaveValue(
    "https://fixture.example.com",
  );
  await expect(page.locator("#status")).toContainText("设置中配对");
  // Exercise the real manifest content script and background MAIN-world adapter.
  await source.locator("#anynote-capture-button").click();
  await expect(page.locator("#capture-page")).toBeVisible();
  await expect(page.locator("#title")).toHaveValue("Synthetic API history");
  await expect(page.locator("#body")).toHaveValue(/Selected answer/);
  await expect(page.locator("#body")).toHaveValue(/data-anynote-card/);
  await expect(page.locator("#body")).not.toHaveValue(
    /image_group|[\uE200-\uE202]/,
  );
  await expect(page.locator("#body")).toHaveValue(/!\[Fixture image\]/);
  await expect(page.locator(".media-thumbnail")).toHaveCount(1);
  await expect
    .poll(() =>
      page
        .locator(".media-thumbnail")
        .evaluateAll(
          (images) =>
            images.length === 1 &&
            images.every(
              (img) =>
                img.complete &&
                img.naturalWidth > 0 &&
                img.src.startsWith("blob:"),
            ),
        ),
    )
    .toBe(true);
  await expect(page.locator("#download, #tasks, #delete-task")).toHaveCount(0);
  await page.screenshot({ path: join(output, "automatic-media.png") });
  const richDownload = page.waitForEvent("download");
  await page.getByRole("button", { name: "导出 .anyclip" }).click();
  const richFile = join(output, "rich.anyclip");
  await (await richDownload).saveAs(richFile);
  const richZip = unzipSync(readFileSync(richFile)),
    richManifest = JSON.parse(
      new TextDecoder().decode(richZip["manifest.json"]),
    );
  assert.equal(richManifest.assets.length, 1);
  assert.equal(richManifest.complete, true);
  assert.ok(
    new TextDecoder()
      .decode(richZip["content.md"])
      .includes("data-anynote-card"),
  );
  assert.deepEqual(Buffer.from(richZip[richManifest.assets[0].path]), png);
  const preview = await browser.newPage();
  await preview.setContent(
    `<html lang="zh-CN"><body style="margin:24px;font:14px system-ui;background:white"><h2>采集卡片预览</h2>${convertComponents(flow).body}</body></html>`,
  );
  await preview.screenshot({
    path: join(output, "card-preview.png"),
    fullPage: true,
  });
  await preview.close();
  await source.close();
  await worker.evaluate(
    async (input) => {
      await chrome.storage.session.set({
        "capture.pending": { ...input, id: crypto.randomUUID() },
      });
    },
    {
      ...conversationMarkdown(history),
      kind: "chatgpt",
      url: "https://chatgpt.com/c/fixture-conversation",
      capturedAt: new Date().toISOString(),
      missing: [{ name: "真实媒体占位测试", reason: "尚未解析的图片" }],
    },
  );
  await expect(page.locator("#title")).toHaveValue("Synthetic API history");
  await expect(
    page.locator('#media [aria-label="真实媒体占位测试"]'),
  ).toHaveCount(1);
  await expect(
    page.locator("#allow-missing, #capture-status, #capture-target"),
  ).toHaveCount(0);
  await expect(page.locator("#media")).toHaveText("");
  const grid = await page.locator("#media").evaluate((element) => {
    const style = getComputedStyle(element);
    const tiles = [...element.children].map((tile) =>
      tile.getBoundingClientRect(),
    );
    return {
      display: style.display,
      columns: style.gridTemplateColumns.split(" ").length,
      square: tiles.every((tile) => Math.abs(tile.width - tile.height) < 1),
      sameRow: tiles.length > 1 && tiles[0].top === tiles[1].top,
    };
  });
  assert.equal(grid.display, "grid");
  assert.ok(grid.columns > 1 && grid.square && grid.sameRow);
  await page.screenshot({ path: join(output, "media-grid.png") });
  const partialDownload = page.waitForEvent("download");
  await page.getByRole("button", { name: "导出 .anyclip" }).click();
  await (await partialDownload).saveAs(join(output, "partial.anyclip"));
  const partialZip = unzipSync(readFileSync(join(output, "partial.anyclip")));
  const partialManifest = JSON.parse(
    new TextDecoder().decode(partialZip["manifest.json"]),
  );
  assert.equal(partialManifest.complete, false);
  assert.ok(
    partialManifest.missing.some((item) => item.name === "真实媒体占位测试"),
  );
  await expect(page.locator("#status")).toContainText("已导出");
  await page.screenshot({
    path: join(output, "missing-feedback.png"),
    fullPage: true,
  });
  await page.goto(`chrome-extension://${id}/index.html#settings`);
  await page.reload();
  await expect(page.locator("#settings-page")).toBeVisible();
  await expect(page.locator("#capture-page")).toBeHidden();
  await page.getByRole("button", { name: "返回采集" }).click();
  await expect(page.locator("#empty-state")).toBeVisible();
  await expect(page.locator(".media-thumbnail")).toHaveCount(0);
  // Queue a capture while the preceding automatic download is still pending.
  let releaseImage;
  const imageGate = new Promise((resolve) => {
    releaseImage = resolve;
  });
  await page.route("https://images.example.com/slow.png", async (route) => {
    await imageGate;
    await imageResponse(route);
  });
  async function capture(input) {
    await worker.evaluate(
      (input) => chrome.storage.session.set({ "capture.pending": input }),
      {
        kind: "chatgpt",
        url: "https://chatgpt.com/c/fixture-conversation",
        missing: [],
        ...input,
      },
    );
  }
  await capture({
    id: "z-older",
    title: "Older capture",
    capturedAt: "2030-01-01T01:00:00Z",
    body: "![Queued](https://images.example.com/slow.png)",
  });
  await expect(page.locator("#title")).toHaveValue("Older capture");
  await expect(page.locator("#export")).toBeDisabled();
  await capture({
    id: "a-newer",
    title: "Newer capture",
    capturedAt: "2030-01-03T01:00:00Z",
    body: "Newer body",
  });
  releaseImage();
  await expect(page.locator("#title")).toHaveValue("Newer capture");
  await expect(page.locator("#export")).toBeEnabled();
  await page.route("https://images.example.com/unsupported.svg", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg"/>',
    }),
  );
  await capture({
    id: "m-middle",
    title: "Middle capture",
    capturedAt: "2030-01-02T01:00:00Z",
    body: "![Unsupported](https://images.example.com/unsupported.svg)",
  });
  await expect(page.locator("#title")).toHaveValue("Middle capture");
  await expect(page.locator("#export")).toBeEnabled();
  await expect(page.locator("#media .media-tile")).toHaveCount(1);
  const failedDownload = page.waitForEvent("download");
  await page.locator("#export").click();
  const failedFile = join(output, "failed-media.anyclip");
  await (await failedDownload).saveAs(failedFile);
  const failedZip = unzipSync(readFileSync(failedFile));
  const failedManifest = JSON.parse(
    new TextDecoder().decode(failedZip["manifest.json"]),
  );
  assert.equal(failedManifest.complete, false);
  assert.match(failedManifest.missing[0].reason, /图片格式暂不支持/);
  await expect(page.locator("#tasks, #delete-task")).toHaveCount(0);
  await page.reload();
  await expect(page.locator("#empty-state")).toBeVisible();
  await expect(page.locator("#capture")).toBeHidden();
  assert.deepEqual(
    await page.evaluate(async () =>
      (await indexedDB.databases()).map((db) => db.name),
    ),
    [],
  );
  let releaseInterruptedImage;
  const interruptedImage = new Promise((resolve) => {
    releaseInterruptedImage = resolve;
  });
  await page.route(
    "https://images.example.com/interrupted.png",
    async (route) => {
      await interruptedImage;
      await imageResponse(route).catch(() => {});
    },
  );
  await capture({
    id: "interrupted-capture",
    title: "Interrupted capture",
    capturedAt: new Date().toISOString(),
    body: "![Interrupted](https://images.example.com/interrupted.png)",
  });
  await expect(page.locator("#title")).toHaveValue("Interrupted capture");
  await expect(page.locator("#export")).toBeDisabled();
  await page.reload();
  releaseInterruptedImage();
  await expect(page.locator("#empty-state")).toBeVisible();
  await expect(page.locator("#capture")).toBeHidden();
  await capture({
    id: "fresh-capture",
    title: "Fresh capture",
    capturedAt: new Date().toISOString(),
    body: "Fresh body",
  });
  await expect(page.locator("#title")).toHaveValue("Fresh capture");
  await expect(page.locator("#export")).toBeEnabled();
  await expect
    .poll(() =>
      worker.evaluate(
        async () =>
          (await chrome.storage.session.get("capture.pending"))[
            "capture.pending"
          ] ?? null,
      ),
    )
    .toBe(null);
  await page.close();
  const reopened = await browser.newPage();
  await reopened.goto(`chrome-extension://${id}/index.html`);
  await expect(reopened.locator("#empty-state")).toBeVisible();
  await expect(reopened.locator("#capture")).toBeHidden();
  await reopened.close();
  assert.deepEqual(errors, []);
  writeFileSync(
    join(output, "result.json"),
    JSON.stringify(
      {
        passed: true,
        browser: browser.browser().version(),
        checks: [
          "extension service worker",
          "selection Range conversion",
          "ChatGPT API fixture and selected branch (not live verification)",
          "archive download",
          "temporary capture cleared on reload and panel close",
          "settings navigation preserves capture and connection form",
          "automatic ChatGPT button after navigation and reload; real capture message flow",
          "rendered image group mapping, image download bytes, inline card and complete rich archive",
          "automatic image downloads and local thumbnails; missing content exports without consent toggle",
          "captures queued during download; new capture replaces previous content without persistent records",
          "unsupported image retains missing reason in export",
          "no horizontal overflow",
          "no page errors",
        ],
      },
      null,
      2,
    ),
  );
  console.log("Browser capture smoke passed; artifacts: tmp/browser-capture");
} finally {
  await browser.close();
  rmSync(profile, { recursive: true, force: true });
  rmSync(extension, { recursive: true, force: true });
}
