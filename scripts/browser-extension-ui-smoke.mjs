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
  const states = ["queued", "applied", "synced", "needs-target"];
  const noteBody = "# 云端笔记\n\n用于侧栏交互验收。";
  const bodyHash = createHash("sha256").update(noteBody).digest("hex");
  let plan, releaseCommit;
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
    if (path === "/v1/library/notebooks")
      return send([
        {
          notebookId: "book",
          lineageId: "lineage",
          generationId: "generation",
          publishedAt: "2026-12-07T02:42:00Z",
        },
      ]);
    if (path.endsWith("/tree")) {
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
    if (path.endsWith("/notes/note"))
      return send({ title: "所有权与生命周期", body: noteBody, resources: [] });
    if (path === "/v1/captures")
      return send(
        states.map((status, i) => ({
          id: `entry-${i}`,
          status,
          createdAt: `2026-12-07T0${i}:45:00Z`,
        })),
      );
    if (path === "/v1/captures/plan") {
      plan = route.request().postDataJSON();
      return send({ missing: [] });
    }
    if (path.endsWith("/commit")) {
      await commitGate;
      return send({ ok: true });
    }
    if (path.includes("/objects/"))
      return route.fulfill({ contentType: "text/plain", body: noteBody });
    if (/\/v1\/captures\/entry-\d$/.test(path)) {
      const index = Number(path.at(-1));
      return send({
        status: states[index],
        targetVersion: 1,
        manifest: {
          title: "采集笔记",
          body: { sha256: bodyHash, size: Buffer.byteLength(noteBody) },
          assets: [],
        },
      });
    }
    throw Error(`Unexpected fixture request: ${path}`);
  });
  await page.goto(
    `chrome-extension://${new URL(worker.url()).host}/index.html`,
  );
  await expect(page.locator("#empty-state")).toBeVisible();
  await page.screenshot({ path: join(output, "empty.png") });
  await page.locator("#empty-settings").click();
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
  await page.locator("summary", { hasText: "研究笔记" }).click();
  await expect(page.locator("#settings-page")).toHaveAttribute(
    "aria-busy",
    "false",
  );
  await page.locator("summary", { hasText: "Rust" }).click();
  await expect(page.locator("#cloud-select-target")).toBeEnabled();
  await page.locator("#cloud-select-target").click();
  await expect(page.locator("#cloud-target")).toHaveText("研究笔记 / Rust");
  await page.screenshot({ path: join(output, "directory.png") });
  await page.getByRole("button", { name: "所有权与生命周期" }).click();
  await expect(page.locator("#cloud-note")).toContainText(noteBody);
  await expect(page.locator("#cloud-detail")).toBeVisible();
  await page.locator("#cloud-close-note").click();
  await expect(page.locator("#cloud-detail")).toBeHidden();
  await page.locator("#directory-tab").focus();
  await page.keyboard.press("ArrowRight");
  await expect(page.locator("#inbox-tab")).toBeFocused();
  await expect(page.locator("#inbox-tab")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(page.locator("#directory-panel")).toBeHidden();
  await expect(page.locator(".inbox-entry")).toHaveCount(4);
  await page.screenshot({ path: join(output, "inbox.png") });
  await page.locator(".inbox-entry").filter({ hasText: "已同步" }).click();
  await expect(
    page.getByRole("button", { name: "清理已同步的采集副本" }),
  ).toBeVisible();
  await page.locator("#cloud-close-note").click();
  await page
    .locator(".inbox-entry")
    .filter({ hasText: "需要重新选择目录" })
    .click();
  await expect(
    page.getByRole("button", { name: "改用当前选中的导入目录" }),
  ).toBeVisible();
  await page.locator("#directory-tab").click();
  await expect(page.locator("#cloud-detail")).toBeHidden();
  await page.locator("#close-settings").click();
  await worker.evaluate(async () => {
    await chrome.storage.session.set({
      "capture.pending": {
        id: crypto.randomUUID(),
        kind: "selection",
        title: "理解 Rust 的所有权与借用",
        html: "<h1>理解 Rust 的所有权与借用</h1><p>所有权转移与不可变借用。</p>",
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
  await expect(page.locator("#export")).toBeDisabled();
  await expect(page.locator("#body")).toBeDisabled();
  await expect.poll(() => plan?.target.parentId).toBe("rust");
  releaseCommit();
  await expect(page.locator("#status")).toContainText("已保存到云端采集箱");
  await expect(page.locator("#export")).toBeEnabled();
  await page.locator("#title").fill("已编辑的标题");
  await page.locator("#body").fill("# 修改后的正文");
  await page.locator("#copy").focus();
  await page.reload();
  await expect(page.locator("#title")).toHaveValue("已编辑的标题");
  await expect(page.locator("#body")).toHaveValue("# 修改后的正文");
  await page.locator("#toggle-media").click();
  await expect(page.locator("#media")).toBeHidden();
  await page.locator("#toggle-media").click();
  await expect(page.locator("#media")).toBeVisible();
  await page.locator("#title").focus();
  assert.deepEqual(
    await page.locator("#title").evaluate((el) => {
      const style = getComputedStyle(el);
      return [style.outlineStyle, style.borderColor];
    }),
    ["none", "rgb(184, 179, 223)"],
  );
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
  await page.screenshot({ path: join(output, "capture.png") });
  await page.locator("#open-settings").click();
  await expect(page.locator("#settings-page")).toBeVisible();
  await page.locator("#cloud-logout").click();
  await expect(page.locator("#cloud-login")).toBeVisible();
  await page.locator("#close-settings").click();
  await expect(page.locator("#capture-target")).toHaveCount(0);
  page.once("dialog", (dialog) => dialog.accept());
  await page.locator("#delete-task").click();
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
