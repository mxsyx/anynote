/**
 * Safe generic video link cards.
 *
 * Normalizes a pasted URL into a whitelisted provider (YouTube, Vimeo,
 * Bilibili) or a generic link card. Embed URLs are never stored: they are
 * recomputed from the provider and its strictly validated video ID, so a
 * hand-edited block cannot smuggle an arbitrary iframe.
 */

/** Supported video card providers. `link` is a generic, non-embeddable card. */
export type VideoProvider = "youtube" | "vimeo" | "bilibili" | "link";

/** Normalized video card identity stored in a `core.video` block. */
export interface VideoCard {
  provider: VideoProvider;
  /** Canonical page URL, used for the open-original link and metadata fetch. */
  url: string;
  /** Provider video ID (absent for generic links). */
  videoId?: string;
}

/**
 * Parse a provider video ID from a URL.
 *
 * Only the exact host allowlist is trusted. Returns `null` when the host or ID
 * does not match, so an unexpected link never reaches an embed template.
 *
 * @param u Parsed URL.
 * @returns Provider and normalized video ID, or `null`.
 */
function providerFromURL(
  u: URL,
): { provider: VideoProvider; videoId: string } | null {
  const host = u.hostname.toLowerCase();
  if (["youtube.com", "www.youtube.com", "m.youtube.com"].includes(host)) {
    const path = u.pathname;
    const id = /^\/(?:embed|shorts|v)\//.test(path)
      ? path.split("/")[2]
      : u.searchParams.get("v");
    if (id && /^[-\w]{11}$/.test(id))
      return { provider: "youtube", videoId: id };
    return null;
  }
  if (host === "youtu.be") {
    const id = u.pathname.slice(1);
    if (/^[-\w]{11}$/.test(id)) return { provider: "youtube", videoId: id };
    return null;
  }
  if (["vimeo.com", "www.vimeo.com", "player.vimeo.com"].includes(host)) {
    const match = u.pathname.match(/\/(?:video\/)?(\d{6,12})(?:\/|$)/);
    if (match) return { provider: "vimeo", videoId: match[1] };
    return null;
  }
  if (["bilibili.com", "www.bilibili.com", "m.bilibili.com"].includes(host)) {
    const match = u.pathname.match(/\/video\/(BV[0-9A-Za-z]{10})(?:\/|$)/);
    if (match) return { provider: "bilibili", videoId: match[1] };
    return null;
  }
  return null;
}

/**
 * Normalize a pasted URL into a video card.
 *
 * Recognized providers yield an embeddable card with a validated ID; any other
 * credential-free HTTPS URL becomes a generic `link` card. Non-HTTPS or invalid
 * URLs return `null`.
 *
 * @param raw Raw URL.
 * @returns The normalized card, or `null`.
 */
export function videoCard(raw: string): VideoCard | null {
  try {
    const u = new URL(raw);
    if (u.protocol !== "https:" || u.username || u.password || !u.hostname)
      return null;
    const provider = providerFromURL(u);
    if (provider) {
      const canonical =
        provider.provider === "youtube"
          ? `https://www.youtube.com/watch?v=${provider.videoId}`
          : u.href;
      return {
        provider: provider.provider,
        videoId: provider.videoId,
        url: canonical,
      };
    }
    return { provider: "link", url: u.href };
  } catch {
    return null;
  }
}

/**
 * Compute the isolated embed URL for a card.
 *
 * The URL is rebuilt from a fixed template and a re-validated ID; a block whose
 * provider/ID pair is inconsistent yields `null` and renders as a link card.
 *
 * @param card Video card.
 * @returns Embed URL, or `null` for generic links or invalid IDs.
 */
export function videoEmbed(card: VideoCard): string | null {
  if (!card.videoId) return null;
  if (card.provider === "youtube" && /^[-\w]{11}$/.test(card.videoId))
    return `https://www.youtube-nocookie.com/embed/${card.videoId}`;
  if (card.provider === "vimeo" && /^\d{6,12}$/.test(card.videoId))
    return `https://player.vimeo.com/video/${card.videoId}`;
  if (card.provider === "bilibili" && /^BV[0-9A-Za-z]{10}$/.test(card.videoId))
    return `https://player.bilibili.com/player.html?bvid=${card.videoId}&autoplay=0`;
  return null;
}
