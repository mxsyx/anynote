/* global chrome */
import { readAsset } from "./store.js";
import { icon } from "./icons.js";
import { sha256, validateCapture } from "@anynote/capture/format.js";
import { requireCloudCapabilities } from "@anynote/protocol/cloud-capabilities.js";

const $ = (id) => document.getElementById(id);
let session, book;
export function cloudPanel({
  freeze,
  onImported,
  status,
  setBusy,
  openSettings,
}) {
  let cloudBusy = false;
  let notebooks = [];
  let pickerBook, pickerTarget, confirmTarget;
  let captureLocked = false;
  const dialog = $("import-dialog");
  $("toggle-code").onclick = () => {
    const visible = $("cloud-code").type === "password";
    $("cloud-code").type = visible ? "text" : "password";
    $("toggle-code").setAttribute("aria-pressed", String(visible));
    $("toggle-code").setAttribute(
      "aria-label",
      visible ? "隐藏配对码" : "显示配对码",
    );
  };
  function selectTarget(target, summary) {
    pickerTarget = target;
    $("import-target").textContent = target.path;
    for (const row of $("import-tree").querySelectorAll("summary"))
      row.setAttribute("aria-current", String(row === summary));
  }
  async function loadPicker() {
    selectTarget({ id: null, path: "笔记本根目录" });
    $("import-tree").replaceChildren();
    $("import-error").hidden = true;
    $("import-confirm").disabled = true;
    $("import-root").disabled = !pickerBook;
    try {
      if (!pickerBook) throw Error("云端暂无笔记本，请在桌面端同步后重试。");
      await tree($("import-tree"));
      $("import-confirm").disabled = false;
    } catch (error) {
      $("import-error").textContent = error.message;
      $("import-error").hidden = false;
    }
  }
  async function chooseTarget(onConfirm) {
    if (!setBusy(true)) return;
    captureLocked = true;
    confirmTarget = onConfirm;
    pickerBook = book;
    $("import-notebook").replaceChildren(
      ...notebooks.map(
        (notebook) =>
          new Option(notebook.name || notebook.notebookId, notebook.notebookId),
      ),
    );
    $("import-notebook").disabled = !pickerBook;
    if (pickerBook) $("import-notebook").value = pickerBook.notebookId;
    dialog.showModal();
    await loadPicker();
  }
  function closePicker() {
    dialog.close();
    confirmTarget = null;
    if (captureLocked) setBusy(false);
    captureLocked = false;
  }
  dialog.oncancel = (event) => {
    event.preventDefault();
    if (!cloudBusy) closePicker();
  };
  $("import-cancel").onclick = closePicker;
  $("import-root").onclick = () =>
    selectTarget({ id: null, path: "笔记本根目录" });
  $("import-notebook").onchange = () =>
    void run(async () => {
      pickerBook = notebooks.find(
        (notebook) => notebook.notebookId === $("import-notebook").value,
      );
      await loadPicker();
    });
  $("import-confirm").onclick = () =>
    void run(async () => {
      if (!pickerBook || !confirmTarget) return;
      dialog.close();
      try {
        await confirmTarget(pickerBook, pickerTarget.id);
      } finally {
        closePicker();
      }
    });
  async function call(path, { method = "GET", body, bytes } = {}) {
    if (!session) throw Error("请先配对登录云端");
    const response = await fetch(session.endpoint + path, {
      method,
      headers: {
        Authorization: `Bearer ${session.token}`,
        "Content-Type": bytes ? "application/octet-stream" : "application/json",
      },
      body: bytes || (body ? JSON.stringify(body) : undefined),
      credentials: "omit",
      redirect: "error",
      signal: AbortSignal.timeout(60000),
    });
    if (!response.ok)
      throw Error(
        response.status === 401
          ? "云端授权已失效，请重新配对"
          : `云端操作失败（${response.status}）`,
      );
    return response;
  }
  const json = async (path, options) => (await call(path, options)).json();
  const base = (notebook = pickerBook) =>
    `/v1/library/${notebook.notebookId}/${notebook.lineageId}/${notebook.generationId}`;
  function button(label, fn, name = "file") {
    const b = document.createElement("button");
    b.append(icon(name), document.createTextNode(label));
    b.onclick = () => void run(fn);
    return b;
  }
  async function run(fn) {
    if (cloudBusy) return;
    cloudBusy = true;
    $("pairing-fields").disabled = true;
    $("cloud-library").disabled = true;
    $("import-fields").disabled = true;
    $("settings-page").setAttribute("aria-busy", "true");
    try {
      await fn();
    } catch (error) {
      if (dialog.open) {
        $("import-error").textContent = error.message;
        $("import-error").hidden = false;
      } else status(error.message);
    } finally {
      cloudBusy = false;
      $("pairing-fields").disabled = false;
      $("cloud-library").disabled = false;
      $("import-fields").disabled = false;
      $("settings-page").setAttribute("aria-busy", "false");
      $("cloud-connect").textContent = "配对登录";
    }
  }
  async function tree(container, parent = null, page = 0, ancestors = []) {
    const value = await json(
      `${base()}/tree?parentId=${parent || "root"}&page=${page}`,
    );
    if (!value.nodes.length && page === 0) {
      const empty = document.createElement("li");
      empty.className = "list-empty";
      empty.textContent = "暂无子目录";
      container.append(empty);
    }
    for (const node of value.nodes) {
      const row = document.createElement("li");
      if (node.kind === "folder") {
        const detail = document.createElement("details"),
          summary = document.createElement("summary"),
          children = document.createElement("ul"),
          path = [...ancestors, node.title];
        summary.append(icon("folder"), document.createTextNode(node.title));
        summary.onclick = (event) => {
          if (cloudBusy) {
            event.preventDefault();
            return;
          }
          selectTarget({ id: node.id, path: path.join(" / ") }, summary);
        };
        detail.append(summary, children);
        detail.ontoggle = () => {
          if (detail.open && !detail.dataset.loaded)
            void run(async () => {
              detail.dataset.loaded = "loading";
              try {
                await tree(children, node.id, 0, path);
                detail.dataset.loaded = "true";
              } catch (error) {
                delete detail.dataset.loaded;
                children.replaceChildren();
                detail.open = false;
                throw error;
              }
            });
        };
        row.append(detail);
      }
      if (row.childElementCount) container.append(row);
    }
    if (value.next !== null) {
      const more = button(
        "更多",
        async () => {
          await tree(container, parent, value.next, ancestors);
          more.remove();
        },
        "more",
      );
      const row = document.createElement("li");
      row.append(more);
      container.append(row);
    }
  }
  async function refresh() {
    if (!session) return;
    requireCloudCapabilities(await json("/v1/capabilities"), [
      "browse-sync-v1",
    ]);
    notebooks = await json("/v1/library/notebooks");
    book =
      notebooks.find((notebook) => notebook.notebookId === book?.notebookId) ||
      notebooks[0];
    $("cloud-empty").hidden = !!book;
    $("cloud-library").hidden = false;
    $("cloud-login").hidden = true;
  }
  function invalidField(id, errorId, message) {
    $(id).setAttribute("aria-invalid", "true");
    $(errorId).textContent = message;
    $(errorId).hidden = false;
    $(id).focus();
  }
  for (const [id, errorId] of [
    ["cloud-endpoint", "endpoint-error"],
    ["cloud-code", "code-error"],
  ]) {
    $(id).oninput = () => {
      $(id).removeAttribute("aria-invalid");
      $(errorId).hidden = true;
    };
  }
  $("cloud-form").onsubmit = (event) => {
    event.preventDefault();
    if (cloudBusy) return;
    let endpoint;
    try {
      endpoint = new URL($("cloud-endpoint").value.trim());
    } catch {
      invalidField(
        "cloud-endpoint",
        "endpoint-error",
        "请输入 HTTPS Worker 根地址",
      );
      return;
    }
    if (
      endpoint.protocol !== "https:" ||
      endpoint.username ||
      endpoint.password ||
      endpoint.search ||
      endpoint.hash ||
      endpoint.pathname !== "/"
    ) {
      invalidField(
        "cloud-endpoint",
        "endpoint-error",
        "请输入 HTTPS Worker 根地址",
      );
      return;
    }
    const code = $("cloud-code").value.trim();
    if (!/^[a-f0-9]{64}$/.test(code)) {
      invalidField(
        "cloud-code",
        "code-error",
        "请输入桌面端生成的一次性配对码",
      );
      return;
    }
    void run(async () => {
      $("cloud-connect").textContent = "正在配对…";
      if (
        !(await chrome.permissions.request({
          origins: [`${endpoint.origin}/*`],
        }))
      )
        throw Error("云端站点未获授权");
      const response = await fetch(endpoint.origin + "/v1/pairings/redeem", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ code }),
        credentials: "omit",
        redirect: "error",
        signal: AbortSignal.timeout(30000),
      });
      if (!response.ok) throw Error("配对失败，请检查配对码是否过期");
      const auth = await response.json();
      session = { ...auth, endpoint: endpoint.origin };
      $("cloud-code").value = "";
      $("cloud-code").type = "password";
      $("toggle-code").setAttribute("aria-pressed", "false");
      $("toggle-code").setAttribute("aria-label", "显示配对码");
      await chrome.storage.session.set({ "capture.cloud": session });
      await refresh();
      status("云端已连接；授权仅保留在本次浏览器会话。");
    });
  };
  $("cloud-refresh").onclick = () => void run(refresh);
  $("cloud-disconnect").onclick = () =>
    void run(async () => {
      session = null;
      book = null;
      notebooks = [];
      await chrome.storage.session.remove("capture.cloud");
      $("cloud-library").hidden = true;
      $("cloud-login").hidden = false;
      status("已断开连接。永久撤销授权可在桌面端采集设备中操作。");
    });
  $("cloud-upload").onclick = () =>
    void run(async () => {
      if (!book) {
        openSettings();
        throw Error("请先在设置中配对登录并刷新目录，再返回采集页导入。");
      }
      await chooseTarget(async (notebook, parentId) => {
        requireCloudCapabilities(await json("/v1/capabilities"), [
          "capture-v1",
        ]);
        const capture = await freeze();
        await validateCapture(capture);
        const path = `/v1/captures/${capture.manifest.captureId}`;
        const plan = await json("/v1/captures/plan", {
          method: "POST",
          body: {
            manifest: capture.manifest,
            target: {
              notebookId: notebook.notebookId,
              lineageId: notebook.lineageId,
              parentId,
              observedGenerationId: notebook.generationId,
            },
          },
        });
        for (const hash of plan.missing) {
          let bytes;
          if (hash === capture.manifest.body.sha256)
            bytes = new TextEncoder().encode(capture.body);
          else {
            const asset = capture.manifest.assets.find(
              (a) => a.sha256 === hash,
            );
            if (!asset) throw Error("上传计划无效");
            const blob = await readAsset(asset.path);
            if (!blob) throw Error("本地资源已丢失，请重新采集");
            bytes = new Uint8Array(await blob.arrayBuffer());
          }
          if ((await sha256(bytes)) !== hash) throw Error("本地资源校验失败");
          status("正在上传采集资源");
          await json(`${path}/objects/${hash}`, { method: "PUT", bytes });
        }
        await json(path + "/commit", { method: "POST" });
        onImported();
        status("已保存到云端采集箱；桌面下次同步时自动归入所选目录。");
      });
    });
  void run(async () => {
    session = (await chrome.storage.session.get("capture.cloud"))[
      "capture.cloud"
    ];
    if (session) await refresh();
  });
}
