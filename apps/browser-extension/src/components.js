import { icon } from "./icons.js";

export function statusBadge(label, state) {
  const badge = document.createElement("span");
  badge.className = "badge";
  badge.classList.add(state);
  badge.textContent = label;
  return badge;
}

export function mediaTile(item, thumbnail) {
  const tile = document.createElement("li");
  tile.className = "media-tile";
  tile.setAttribute("aria-label", item.name);
  const preview = icon("image");
  tile.append(preview);
  if (thumbnail)
    void thumbnail
      .then((url) => {
        if (!url || !tile.isConnected) return;
        const image = document.createElement("img");
        image.className = "media-thumbnail";
        image.alt = "";
        image.src = url;
        image.onerror = () => image.replaceWith(preview);
        preview.replaceWith(image);
      })
      .catch(() => {});
  return tile;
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
