// URLs for the `sonora://` image protocol (see docs/specs/cache.md). Images are
// downloaded, resized and cached by Rust; the WebView only sees local URLs.

/** Custom protocols are exposed as http://<scheme>.localhost on Windows and
 *  Android (WebView2 and Android's WebView don't load unknown schemes). */
const httpScheme = typeof navigator !== "undefined" && /windows|android/i.test(navigator.userAgent);
export const BASE = httpScheme ? "http://sonora.localhost/" : "sonora://localhost/";

const SIZES = [64, 128, 256, 512, 1024] as const;
/** Thumbnail URLs of local files (see `crates/library/src/local.rs`). */
const LOCAL_COVER = "sonora-cover:";

/** base64url without padding, UTF-8 safe. */
export function encodeUrl(url: string): string {
  const bytes = new TextEncoder().encode(url);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Rounds up to a cached size, accounting for high-DPI screens. */
export function normalizedSize(cssPx: number, dpr = globalThis.devicePixelRatio ?? 1): number {
  const px = Math.ceil(cssPx * Math.min(dpr, 2));
  return SIZES.find((s) => s >= px) ?? 1024;
}

/** Local URL for a remote thumbnail at `cssPx` CSS pixels. */
export function imgUrl(url: string | null | undefined, cssPx: number): string | undefined {
  if (!url) return undefined;
  // Already local (e.g. a custom playlist cover): serve as is.
  if (url.startsWith(BASE)) return url;
  // Cover of an imported local file, stored by Sonora.
  if (url.startsWith(LOCAL_COVER)) return coverUrl(url.slice(LOCAL_COVER.length)) ?? undefined;
  return `${BASE}img/${encodeUrl(url)}?s=${normalizedSize(cssPx)}`;
}

/** ASCII art of a thumbnail, `cols` characters wide (plain text). Remote
 *  thumbnails only: local covers return undefined. */
export function asciiUrl(url: string, cols: number): string | undefined {
  if (url.startsWith(BASE) || url.startsWith(LOCAL_COVER)) return undefined;
  return `${BASE}art/ascii/${encodeUrl(url)}?w=${Math.round(cols)}`;
}

/** Aurora blob of one color (hex without "#"), made in Rust. */
export function blobUrl(hex: string): string {
  return `${BASE}art/blob/${hex.replace("#", "")}`;
}

/** Two-color version of a thumbnail (`dark` → `light`, hex without `#`),
 *  processed in Rust. Local covers are returned as they are. */
export function duotoneUrl(
  url: string | null | undefined,
  cssPx: number,
  dark: string,
  light: string,
): string | undefined {
  if (!url) return undefined;
  if (url.startsWith(BASE) || url.startsWith(LOCAL_COVER)) return imgUrl(url, cssPx);
  return `${BASE}art/duotone/${encodeUrl(url)}?s=${normalizedSize(cssPx)}&a=${dark}&b=${light}`;
}

/** Custom playlist cover stored by Sonora (`cover_path` file name). */
export function coverUrl(name: string | null | undefined): string | null {
  return name ? `${BASE}cover/${encodeURIComponent(name)}` : null;
}

/** Blurred 64 px background for color fields (never CSS blur on large areas). */
export function blurUrl(url: string | null | undefined): string | undefined {
  return url ? `${BASE}art/blur/${encodeUrl(url)}` : undefined;
}

export interface Palette {
  colors: { hex: string; weight: number }[];
  /** Readable on dark backgrounds (L* 70–75). */
  accent: string;
}

/** Dominant colors of an artwork (computed and cached in Rust). */
export async function fetchPalette(url: string): Promise<Palette | null> {
  try {
    const res = await fetch(`${BASE}art/palette/${encodeUrl(url)}`);
    return res.ok ? ((await res.json()) as Palette) : null;
  } catch {
    return null;
  }
}

/** Muted video of the video mode, proxied by Rust in byte ranges. */
export function videoUrl(videoId: string, maxHeight: number): string {
  return `${BASE}video/${encodeURIComponent(videoId)}?h=${maxHeight}`;
}
