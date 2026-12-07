import { icon } from "./icons.js";

export function statusBadge(label, state) {
  const badge = document.createElement("span");
  badge.className = "badge";
  badge.classList.add(state);
  badge.textContent = label;
  return badge;
}

export function mediaRow(item, missing = false, thumbnail) {
  const row = document.createElement("li");
  row.className = "media-row";
  const name = document.createElement("span");
  name.className = "media-name";
  name.textContent = item.name;
  const error = item.error || item.reason;
  if (error) {
    const reason = document.createElement("small");
    reason.textContent = error;
    name.append(reason);
  }
  const state = missing ? "missing" : item.status;
  const label =
    {
      saved: "已保存",
      downloading: "下载中",
      failed: "下载失败",
      missing: "未转换",
    }[state] || "待下载";
  const preview = icon("image");
  row.append(preview, name, statusBadge(label, state || "pending"));
  if (thumbnail)
    void thumbnail
      .then((url) => {
        if (!url || !row.isConnected) return;
        const image = document.createElement("img");
        image.className = "media-thumbnail";
        image.alt = "";
        image.src = url;
        image.onerror = () => image.replaceWith(preview);
        preview.replaceWith(image);
      })
      .catch(() => {});
  return row;
}

export function bindTabs(tabs, onChange) {
  function select(index) {
    tabs.forEach((tab, i) => {
      tab.setAttribute("aria-selected", String(i === index));
      tab.tabIndex = i === index ? 0 : -1;
      document.getElementById(tab.getAttribute("aria-controls")).hidden =
        i !== index;
    });
    onChange?.();
  }
  tabs.forEach((tab, index) => {
    tab.onclick = () => select(index);
    tab.onkeydown = (event) => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key))
        return;
      event.preventDefault();
      const next =
        event.key === "Home"
          ? 0
          : event.key === "End"
            ? tabs.length - 1
            : (index + (event.key === "ArrowLeft" ? -1 : 1) + tabs.length) %
              tabs.length;
      select(next);
      tabs[next].focus();
    };
  });
  return select;
}
