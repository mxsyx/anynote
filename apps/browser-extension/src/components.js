import { icon } from "./icons.js";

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
