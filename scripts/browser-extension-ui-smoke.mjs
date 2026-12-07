import { chromium } from "playwright";
import { expect } from "@playwright/test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  mkdirSync,
  mkdtempSync,
  cpSync,
  readFileSync,
  writeFileSync,
  rmSync,
} from "node:fs";
import { resolve, join } from "node:path";
/* global chrome */

const output = resolve("tmp/browser-extension-ui");
mkdirSync(output, { recursive: true });
const profile = mkdtempSync(join(output, "profile-"));
const extension = mkdtempSync(join(output, "extension-"));
cpSync(resolve("apps/browser-extension/dist"), extension, { recursive: true });
const manifest = JSON.parse(
  readFileSync(join(extension, "manifest.json"), "utf8"),
);
manifest.host_permissions.push("https://cloud.example.com/*");
writeFileSync(join(extension, "manifest.json"), JSON.stringify(manifest));
const browser = await chromium.launchPersistentContext(profile, {
  headless: true,
  channel: "chromium",
  executablePath: process.env.CAPTURE_CHROMIUM || undefined,
  ignoreDefaultArgs: ["--disable-extensions"],
  args: [
    `--disable-extensions-except=${extension}`,
    `--load-extension=${extension}`,
  ],
  viewport: { width: 400, height: 860 },
});
try {
  const worker =
    browser.serviceWorkers()[0] ||
    (await browser.waitForEvent("serviceworker"));
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const uploaded = new Map();
  let plan, releaseCommit;
  let emptyLibrary = true;
  let treeRequests = 0;
  let planCount = 0;
  let failTree = false;
  const commitGate = new Promise((resolve) => {
    releaseCommit = resolve;
  });
  await page.route("https://cloud.example.com/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    const send = (json) => route.fulfill({ json });
    if (path === "/v1/pairings/redeem")
      return send({ token: "synthetic-ui-token" });
    if (path === "/v1/capabilities")
      return send({
        protocolVersion: 1,
        schemaVersions: [5],
        capabilities: ["browse-sync-v1", "capture-v1"],
      });
    if (path === "/v1/library/notebooks") {
      if (emptyLibrary) return send([]);
      return send([
        {
          notebookId: "book",
          name: "笔记本一",
          lineageId: "lineage",
          generationId: "generation",
          publishedAt: "2026-12-07T02:42:00Z",
        },
        {
          notebookId: "other-book",
          name: "笔记本二",
          lineageId: "other-lineage",
          generationId: "other-generation",
        },
      ]);
    }
    if (path.endsWith("/tree")) {
      treeRequests++;
      if (failTree) return route.fulfill({ status: 503, json: {} });
      const parent = url.searchParams.get("parentId");
      return send({
        nodes:
          parent === "root"
            ? [{ id: "research", title: "研究笔记", kind: "folder" }]
            : parent === "research"
              ? [{ id: "rust", title: "Rust", kind: "folder" }]
              : [{ id: "note", title: "所有权与生命周期", kind: "note" }],
        next: null,
      });
    }
    if (path === "/v1/captures/plan") {
      plan = route.request().postDataJSON();
      planCount++;
      return send({
        missing: [
          plan.manifest.body.sha256,
          ...plan.manifest.assets.map((asset) => asset.sha256),
        ],
      });
    }
    if (path.includes("/objects/") && route.request().method() === "PUT") {
      const bytes = route.request().postDataBuffer();
      const hash = path.split("/").at(-1);
      assert.equal(createHash("sha256").update(bytes).digest("hex"), hash);
      uploaded.set(hash, bytes);
      return send({ ok: true });
    }
    if (path.endsWith("/commit")) {
      await commitGate;
      return send({ ok: true });
    }
    throw Error(`Unexpected fixture request: ${path}`);
  });
  await page.goto(
    `chrome-extension://${new URL(worker.url()).host}/index.html`,
  );
  await expect(page.locator("#empty-state")).toBeVisible();
  await page.screenshot({ path: join(output, "empty.png") });
  await page.locator("#empty-settings").click();
  await expect(page.locator(".pairing-help p").first()).toBeVisible();
  await expect(page.locator(".pairing-help summary")).toHaveCount(0);
  await expect(page.locator("#close-settings")).toHaveText("");
  await expect(page.getByRole("button", { name: "返回采集" })).toBeVisible();
  await expect(
    page.getByText("授权仅在本次浏览器会话有效。", { exact: true }),
  ).toHaveCount(0);
  await page.locator("#cloud-connect").click();
  await expect(page.locator("#cloud-endpoint")).toBeFocused();
  await expect(page.locator("#endpoint-error")).toBeVisible();
  await page.locator("#cloud-endpoint").fill("https://cloud.example.com");
  await page.locator("#cloud-connect").click();
  await expect(page.locator("#cloud-code")).toBeFocused();
  await expect(page.locator("#code-error")).toBeVisible();
  await page.locator("#cloud-code").fill("a".repeat(64));
  await page.getByRole("button", { name: "显示配对码" }).click();
  await expect(page.locator("#cloud-code")).toHaveAttribute("type", "text");
  await page.getByRole("button", { name: "隐藏配对码" }).click();
  await expect(page.locator("#cloud-code")).toHaveAttribute("type", "password");
  await page.screenshot({ path: join(output, "pairing.png") });
  await page.locator("#cloud-code").press("Enter");
  await expect(page.locator("#cloud-library")).toBeVisible();
  await expect(page.locator("#cloud-code")).toHaveValue("");
  await expect(page.locator("#cloud-login")).toBeHidden();
  await expect(page.getByRole("button", { name: "断开连接" })).toHaveText("");
  await expect(page.locator("#cloud-disconnect svg")).toHaveCount(1);
  await expect(
    page.locator(
      "#cloud-notebook, #cloud-tree, #cloud-inbox, #cloud-detail, [role=tablist]",
    ),
  ).toHaveCount(0);
  await expect(page.locator("#cloud-empty")).toBeVisible();
  await expect(page.locator("#cloud-library button")).toHaveCount(2);
  await expect(page.locator("#status")).toBeHidden({ timeout: 6000 });
  await page.screenshot({ path: join(output, "settings-empty.png") });
  emptyLibrary = false;
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await expect(page.locator("#cloud-empty")).toBeHidden();
  await expect(page.locator("#settings-page")).toHaveAttribute(
    "aria-busy",
    "false",
  );
  assert.equal(treeRequests, 0);
  await page.screenshot({ path: join(output, "settings.png") });
  await page.locator("#close-settings").click();
  await worker.evaluate(async () => {
    await chrome.storage.session.set({
      "capture.pending": {
        id: crypto.randomUUID(),
        kind: "selection",
        title: "理解 Rust 的所有权与借用",
        html: '<h1>理解 Rust 的所有权与借用</h1><p>所有权转移与不可变借用。</p><img alt="图解" src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=" />',
        url: "https://example.com/rust",
        capturedAt: new Date().toISOString(),
      },
    });
  });
  await expect(page.locator("#title")).toHaveValue("理解 Rust 的所有权与借用");
  await expect(
    page.locator("#capture-target, #capture-status, #allow-missing"),
  ).toHaveCount(0);
  await page.locator("#cloud-upload").click();
  await expect(page.locator("#import-dialog")).toBeVisible();
  await expect(page.locator("#import-confirm")).toBeEnabled();
  assert.equal(planCount, 0);
  await page.locator("#import-cancel").click();
  await expect(page.locator("#export")).toBeEnabled();
  assert.equal(planCount, 0);
  failTree = true;
  await page.locator("#cloud-upload").click();
  await expect(page.locator("#import-error")).toContainText("503");
  await expect(page.locator("#import-confirm")).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(page.locator("#export")).toBeEnabled();
  failTree = false;
  await page.locator("#cloud-upload").click();
  await expect(page.locator("#import-confirm")).toBeEnabled();
  await page.locator("#import-notebook").selectOption("book");
  await expect(page.locator("#import-confirm")).toBeEnabled();
  await page
    .locator("#import-tree summary")
    .filter({ hasText: "研究笔记" })
    .click();
  await expect(page.locator("#import-target")).toHaveText("研究笔记");
  await expect(page.locator("#import-fields")).toBeEnabled();
  await page.locator("#import-notebook").selectOption("other-book");
  await expect(page.locator("#import-target")).toHaveText("笔记本根目录");
  await expect(page.locator("#import-confirm")).toBeEnabled();
  await page
    .locator("#import-tree summary")
    .filter({ hasText: "研究笔记" })
    .click();
  await expect(page.locator("#import-fields")).toBeEnabled();
  await page
    .locator("#import-tree summary")
    .filter({ hasText: "Rust" })
    .click();
  await expect(page.locator("#import-target")).toHaveText("研究笔记 / Rust");
  await expect(page.locator("#import-fields")).toBeEnabled();
  for (const width of [320, 360, 400, 480]) {
    await page.setViewportSize({ width, height: 700 });
    const bounds = await page.locator("#import-dialog").boundingBox();
    assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= width);
    await expect(page.locator("#import-confirm")).toBeInViewport();
  }
  await page.setViewportSize({ width: 400, height: 860 });
  await page.screenshot({ path: join(output, "import-directory.png") });
  await page.locator("#import-confirm").click();
  await expect(page.locator("#export")).toBeDisabled();
  await expect(page.locator("#body")).toBeDisabled();
  await expect.poll(() => plan?.target.parentId).toBe("rust");
  assert.equal(plan.target.notebookId, "other-book");
  assert.equal(plan.target.lineageId, "other-lineage");
  await expect.poll(() => uploaded.size).toBe(2);
  assert.equal(plan.manifest.assets.length, 1);
  assert.equal(
    uploaded.get(plan.manifest.assets[0].sha256).length,
    plan.manifest.assets[0].size,
  );
  releaseCommit();
  await expect(page.locator("#status")).toContainText("已保存到云端采集箱");
  await expect(page.locator("#export")).toBeEnabled();
  const firstCaptureId = plan.manifest.captureId;
  await page.locator("#copy").focus();
  await page.locator("#cloud-upload").click();
  await expect(page.locator("#import-confirm")).toBeEnabled();
  await expect(page.locator("#import-target")).toHaveText("笔记本根目录");
  assert.equal(planCount, 1);
  await page
    .locator("#import-tree summary")
    .filter({ hasText: "研究笔记" })
    .click();
  await expect(page.locator("#import-fields")).toBeEnabled();
  await page.locator("#import-root").click();
  await expect(page.locator("#import-target")).toHaveText("笔记本根目录");
  await page.locator("#import-confirm").click();
  await expect.poll(() => planCount).toBe(2);
  assert.equal(plan.target.parentId, null);
  assert.notEqual(plan.manifest.captureId, firstCaptureId);
  await expect(page.locator("#export")).toBeEnabled();
  await page.locator("#title").fill("已编辑的标题");
  await page.locator("#body").fill("# 修改后的正文");
  await page.locator("#copy").focus();
  await page.locator("#open-settings").click();
  await page.locator("#close-settings").click();
  await expect(page.locator("#capture-page")).toBeVisible();
  await expect(page.locator("#title")).toHaveValue("已编辑的标题");
  await expect(page.locator("#body")).toHaveValue("# 修改后的正文");
  await expect(page.locator("#toggle-media")).toHaveCount(0);
  await expect(page.locator("#media .media-thumbnail")).toHaveCount(1);
  await page.locator("#title").focus();
  await expect
    .poll(() =>
      page.locator("#title").evaluate((el) => {
        const style = getComputedStyle(el);
        return [style.outlineStyle, style.borderColor];
      }),
    )
    .toEqual(["none", "rgb(184, 179, 223)"]);
  const layout = [];
  for (const width of [320, 360, 400, 480]) {
    await page.setViewportSize({ width, height: 700 });
    const result = await page.evaluate(() => ({
      width: innerWidth,
      overflow: document.documentElement.scrollWidth > innerWidth,
      footerBottom: document
        .querySelector(".capture-footer")
        .getBoundingClientRect().bottom,
    }));
    assert.equal(result.overflow, false);
    assert.ok(result.footerBottom <= 700);
    layout.push(result);
  }
  await page.setViewportSize({ width: 400, height: 860 });
  await expect(page.locator("#status")).toBeHidden({ timeout: 6000 });
  await expect(page.locator(".capture-footer")).toBeInViewport();
  await page.screenshot({ path: join(output, "capture.png") });
  await page.locator("#open-settings").click();
  await expect(page.locator("#settings-page")).toBeVisible();
  await page.locator("#cloud-disconnect").click();
  await expect(page.locator("#cloud-login")).toBeVisible();
  await page.locator("#close-settings").click();
  await expect(page.locator("#capture-target")).toHaveCount(0);
  await expect(page.locator("#download, #tasks, #delete-task")).toHaveCount(0);
  await page.reload();
  await expect(page.locator("#empty-state")).toBeVisible();
  await expect(page.locator("#capture")).toBeHidden();
  assert.deepEqual(errors, []);
  writeFileSync(
    join(output, "result.json"),
    JSON.stringify(
      {
        passed: true,
        service: "synthetic fixture; not live cloud acceptance",
        layout,
      },
      null,
      2,
    ),
  );
  console.log(
    "Browser extension UI smoke passed; artifacts: tmp/browser-extension-ui",
  );
} finally {
  await browser.close();
  rmSync(profile, { recursive: true, force: true });
  rmSync(extension, { recursive: true, force: true });
}
