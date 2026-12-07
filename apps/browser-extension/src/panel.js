import { decorateButtons } from "./icons.js";
import { cloudPanel } from "./cloud.js";
import { mediaRow } from "./components.js";
/* global chrome */
import "./style.css";
import { draft } from "./convert.js";
import { saveTask, tasks, deleteTask, readAsset } from "./store.js";
import { downloadMedia, mediaOrigin } from "./media.js";
import { copyMarkdown, rewriteLinks } from "@anynote/capture/markdown.js";
import {
  captureLimits,
  sha256,
  captureManifestSchema,
} from "@anynote/capture/format.js";

const $ = (id) => document.getElementById(id);
decorateButtons();
function showPage() {
  const settings = location.hash === "#settings";
  $("capture-page").hidden = settings;
  $("settings-page").hidden = !settings;
  $("open-settings").hidden = settings;
  $("close-settings").hidden = !settings;
  $("brand").hidden = settings;
  $("settings-title").hidden = !settings;
  document.title = settings ? "AnyNote 设置" : "AnyNote 采集";
}
$("open-settings").onclick = () => {
  location.hash = "settings";
};
$("empty-settings").onclick = $("open-settings").onclick;
$("toggle-media").onclick = () => {
  const expanded = $("toggle-media").getAttribute("aria-expanded") !== "true";
  $("toggle-media").setAttribute("aria-expanded", String(expanded));
  $("media").hidden = !expanded;
};
$("close-settings").onclick = () => {
  location.hash = "capture";
};
window.addEventListener("hashchange", () => {
  showPage();
  (location.hash === "#settings"
    ? $("close-settings")
    : $("open-settings")
  ).focus();
  window.scrollTo(0, 0);
});
showPage();
let current,
  controller,
  worker,
  busy = false;
let notificationTimer;
const thumbnails = new Map();
const pending = [];
const received = new Set();
let processing = false;
function status(message) {
  clearTimeout(notificationTimer);
  $("status").textContent = message;
  $("status").hidden = !message;
  notificationTimer = setTimeout(() => {
    $("status").hidden = true;
  }, 5000);
}
function pruneThumbnails(paths = new Set()) {
  for (const [path, entry] of thumbnails) {
    if (paths.has(path)) continue;
    if (entry.url) URL.revokeObjectURL(entry.url);
    thumbnails.delete(path);
  }
}
function thumbnail(item) {
  if (
    item.status !== "saved" ||
    !/^image\/(png|jpeg|webp|gif)$/.test(item.asset?.mime)
  )
    return;
  const path = item.asset.path;
  if (!thumbnails.has(path)) {
    const entry = {};
    thumbnails.set(path, entry);
    entry.promise = readAsset(path).then((blob) => {
      if (!blob || thumbnails.get(path) !== entry) return;
      entry.url = URL.createObjectURL(blob);
      return entry.url;
    });
  }
  return thumbnails.get(path).promise;
}
async function persist() {
  if (!current) return;
  // Network URLs (especially signed URLs) are deliberately not persisted on disk.
  await saveTask({
    ...current,
    media: current.media.map(({ url: _url, ...item }) => item),
  });
  const list = await tasks();
  $("tasks").replaceChildren(
    ...list.map((task) => {
      const option = document.createElement("option");
      option.value = task.id;
      option.textContent = task.title;
      return option;
    }),
  );
  $("tasks").value = current.id;
}
function render() {
  const locked = busy || processing;
  $("capture").hidden = !current;
  $("empty-state").hidden = !!current;
  $("capture").setAttribute("aria-busy", String(locked));
  pruneThumbnails(
    new Set(current?.media.map((item) => item.asset?.path) || []),
  );
  if (!current) return;
  $("title").value = current.title;
  $("body").value = current.body;
  $("source").textContent = current.source.url;
  $("source").title = current.source.url;
  $("media").replaceChildren(
    ...current.media.map((item) => mediaRow(item, false, thumbnail(item))),
    ...current.missing.map((item) => mediaRow(item, true)),
  );
  $("download").disabled =
    locked || !current.media.some((item) => item.status !== "saved");
  for (const id of [
    "delete-task",
    "export",
    "copy",
    "cloud-upload",
    "title",
    "body",
    "tasks",
  ])
    $(id).disabled = locked;
}
async function receive(input) {
  if (!input || received.has(input.id)) return;
  received.add(input.id);
  pending.push(input);
  await drain();
}
async function drain() {
  if (busy || processing) return;
  processing = true;
  try {
    while (pending.length && !busy) {
      const input = pending.shift();
      try {
        if (input.error) throw Error(input.error);
        status("");
        current = draft(input);
        await persist();
        render();
        if (location.hash === "#settings") location.hash = "capture";
        await downloadCurrent();
      } catch (error) {
        status(error.message);
      } finally {
        const stored = (await chrome.storage.session.get("capture.pending"))[
          "capture.pending"
        ];
        if (stored?.id === input.id)
          await chrome.storage.session.remove("capture.pending");
      }
    }
  } finally {
    processing = false;
    render();
  }
}
$("tasks").onchange = async () => {
  if (busy || processing) return;
  current = (await tasks()).find((task) => task.id === $("tasks").value);
  render();
};
for (const field of ["title", "body"])
  $(field).onchange = () => {
    if (!current) return;
    current[field] = $(field).value;
    delete current.frozen;
    void persist().catch((error) => status(error.message));
  };

$("download").onclick = async () => {
  if (!current || busy || processing) return;
  const origins = new Set();
  for (const item of current.media.filter((m) => m.status !== "saved"))
    try {
      if (item.url && !item.url.startsWith("data:"))
        origins.add(mediaOrigin(item.url));
    } catch {}
  // Request permissions in the click stack, before any fetch or IndexedDB work.
  const permission = origins.size
    ? chrome.permissions.request({ origins: [...origins] })
    : Promise.resolve(true);
  await downloadCurrent(permission);
};

async function downloadCurrent(permission = Promise.resolve(true)) {
  if (
    !current ||
    busy ||
    !current.media.some((item) => item.status !== "saved")
  )
    return;
  busy = true;
  render();
  controller = new AbortController();
  try {
    if (!(await permission)) throw Error("媒体站点未获授权");
    let total = current.media.reduce((n, m) => n + (m.asset?.size || 0), 0);
    // One bounded resource at a time avoids four simultaneous decoded image buffers.
    for (const item of current.media.filter((m) => m.status !== "saved")) {
      item.status = "downloading";
      render();
      try {
        if (
          item.url &&
          !item.url.startsWith("data:") &&
          !(await chrome.permissions.contains({
            origins: [mediaOrigin(item.url)],
          }))
        )
          throw Error("媒体站点未获授权，请点击下载媒体授权后重试");
        const asset = await downloadMedia(
          item,
          controller.signal,
          captureLimits.totalBytes - total,
        );
        if (total + asset.size > captureLimits.totalBytes)
          throw Error("总媒体超过 80 MiB");
        total += asset.size;
        item.asset = asset;
        item.status = "saved";
        delete item.error;
      } catch (error) {
        item.status = "failed";
        item.error = error.message;
      }
      delete current.frozen;
      await persist();
      render();
    }
    if (current.media.some((item) => item.status !== "saved"))
      status("部分媒体未能下载，缺失说明会保留在采集包中。");
  } catch (error) {
    status(error.message);
  } finally {
    busy = false;
    controller = null;
    render();
    void drain();
  }
}

async function freeze() {
  if (!current) throw Error("请先采集内容");
  const failed = current.media.filter((m) => m.status !== "saved");
  if (current.frozen) return current.frozen;
  const mapping = new Map(
    current.media.map((m) => [
      `anynote-capture:${m.id}`,
      m.status === "saved" ? m.asset.path : null,
    ]),
  );
  const body = rewriteLinks(current.body, (url) =>
    mapping.has(url) ? mapping.get(url) : url,
  );
  const bytes = new TextEncoder().encode(body);
  const assets = [
    ...new Map(
      current.media
        .filter((m) => m.status === "saved")
        .map((m) => [m.asset.sha256, m.asset]),
    ).values(),
  ];
  const missing = [
    ...current.missing,
    ...failed.map((m) => ({
      name: m.name,
      reason: m.error || "媒体未下载，已保留缺失说明",
    })),
  ];
  const manifest = captureManifestSchema.parse({
    format: "anynote.capture",
    version: 1,
    captureId: crypto.randomUUID(),
    title: current.title || "采集笔记",
    source: current.source,
    body: {
      path: "content.md",
      size: bytes.length,
      sha256: await sha256(bytes),
    },
    assets,
    missing,
    complete: missing.length === 0,
  });
  current.frozen = { manifest, body };
  await persist();
  return current.frozen;
}
$("copy").onclick = () => {
  if (!current) return;
  // The clipboard call stays in the user gesture. It never waits on downloads.
  void navigator.clipboard
    .writeText(copyMarkdown(current.body))
    .then(() => status("已复制 Markdown；私有或本地媒体文件不包含在文本中。"))
    .catch((error) => status(error.message));
};
$("export").onclick = async () => {
  if (!current || busy || processing) return;
  busy = true;
  render();
  try {
    const capture = await freeze();
    status("正在生成采集包");
    worker = new Worker(new URL("./package-worker.js", import.meta.url), {
      type: "module",
    });
    const blob = await new Promise((resolve, reject) => {
      worker.onmessage = (e) =>
        e.data.error ? reject(Error(e.data.error)) : resolve(e.data.blob);
      worker.onerror = (e) => reject(Error(e.message || "采集包生成失败"));
      worker.postMessage(capture);
    });
    const url = URL.createObjectURL(blob),
      link = document.createElement("a");
    link.href = url;
    link.download = `${current.title.replace(/[^\p{L}\p{N}_. -]/gu, "_").slice(0, 100) || "capture"}.anyclip`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    status(
      capture.manifest.complete
        ? "已导出完整采集包。"
        : "已导出，包内明确记录了缺失媒体。",
    );
  } catch (error) {
    status(error.message);
  } finally {
    worker?.terminate();
    worker = null;
    busy = false;
    render();
    void drain();
  }
};
window.addEventListener("pagehide", () => {
  pruneThumbnails();
  clearTimeout(notificationTimer);
  controller?.abort();
  worker?.terminate();
});
cloudPanel({
  freeze,
  status,
  openSettings: () => {
    location.hash = "settings";
  },
  setBusy: (value) => {
    if (value && (busy || processing)) return false;
    busy = value;
    render();
    if (!busy) void drain();
    return true;
  },
});

$("delete-task").onclick = async () => {
  if (
    !current ||
    busy ||
    processing ||
    !confirm("删除这条本地采集记录及其未共享的媒体？")
  )
    return;
  busy = true;
  render();
  try {
    await deleteTask(current.id);
    current = (await tasks())[0];
    await persist();
    if (!current) $("tasks").replaceChildren();
    render();
    status("本地记录已删除。");
  } catch (error) {
    status(error.message);
  } finally {
    busy = false;
    render();
    void drain();
  }
};

const previous = await tasks();
current = previous[0];
if (current) {
  await persist();
  render();
}
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "session" && changes["capture.pending"]?.newValue)
    void receive(changes["capture.pending"].newValue);
});
await receive(
  (await chrome.storage.session.get("capture.pending"))["capture.pending"],
);
