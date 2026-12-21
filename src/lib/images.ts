// URLs for the `sonora://` image protocol (see docs/specs/cache.md). Images are
// downloaded, resized and cached by Rust; the WebView only sees local URLs.
// The web version has no Rust: it asks YouTube's image servers for the size
// directly and does the light work (palette, blob) in the page.
import { isWeb } from "./platform";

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

/** A remote thumbnail at `size` px from Google's image servers (web version). */
export function sizedRemote(url: string, size: number): string {
  // lh3.googleusercontent.com/...=w120-h120-l90-rj → the size asked for.
  if (/googleusercontent\.com|ggpht\.com/.test(url)) {
    return `${url.replace(/=[^/=]*$/, "")}=w${size}-h${size}-l90-rj`;
  }
  return url;
}

/** Local URL for a remote thumbnail at `cssPx` CSS pixels. */
export function imgUrl(url: string | null | undefined, cssPx: number): string | undefined {
  if (!url) return undefined;
  if (isWeb)
    return url.startsWith(LOCAL_COVER) ? undefined : sizedRemote(url, normalizedSize(cssPx));
  // Already local (e.g. a custom playlist cover): serve as is.
  if (url.startsWith(BASE)) return url;
  // Cover of an imported local file, stored by Sonora.
  if (url.startsWith(LOCAL_COVER)) return coverUrl(url.slice(LOCAL_COVER.length)) ?? undefined;
  return `${BASE}img/${encodeUrl(url)}?s=${normalizedSize(cssPx)}`;
}

/** ASCII art of a thumbnail, `cols` characters wide (plain text). Remote
 *  thumbnails only: local covers return undefined. */
export function asciiUrl(url: string, cols: number): string | undefined {
  if (isWeb) return undefined;
  if (url.startsWith(BASE) || url.startsWith(LOCAL_COVER)) return undefined;
  return `${BASE}art/ascii/${encodeUrl(url)}?w=${Math.round(cols)}`;
}

/** Aurora blob of one color (hex without "#"), made in Rust. */
export function blobUrl(hex: string): string {
  if (isWeb) {
    const c = hex.replace("#", "");
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><radialGradient id="g"><stop offset="0" stop-color="#${c}"/><stop offset="1" stop-color="#${c}" stop-opacity="0"/></radialGradient></defs><circle cx="50" cy="50" r="50" fill="url(#g)"/></svg>`;
    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
  }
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
  if (isWeb || url.startsWith(BASE) || url.startsWith(LOCAL_COVER)) return imgUrl(url, cssPx);
  return `${BASE}art/duotone/${encodeUrl(url)}?s=${normalizedSize(cssPx)}&a=${dark}&b=${light}`;
}

/** Custom playlist cover stored by Sonora (`cover_path` file name). */
export function coverUrl(name: string | null | undefined): string | null {
  if (isWeb) return null;
  return name ? `${BASE}cover/${encodeURIComponent(name)}` : null;
}

/** Blurred 64 px background for color fields (never CSS blur on large areas). */
export function blurUrl(url: string | null | undefined): string | undefined {
  if (isWeb) return imgUrl(url, 64);
  return url ? `${BASE}art/blur/${encodeUrl(url)}` : undefined;
}

export interface Palette {
  colors: { hex: string; weight: number }[];
  /** Readable on dark backgrounds (L* 70–75). */
  accent: string;
}

/** Dominant colors of an artwork (computed and cached in Rust). */
export async function fetchPalette(url: string): Promise<Palette | null> {
  if (isWeb) return webPalette(url);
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

/** Palette in the page (web version): a 24 px copy of the artwork, colors
 *  counted in coarse buckets, the accent lifted to a readable lightness. */
async function webPalette(url: string): Promise<Palette | null> {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = sizedRemote(url, 64);
  try {
    await img.decode();
    const size = 24;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = size;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, size, size);
    const px = ctx.getImageData(0, 0, size, size).data;
    const buckets = new Map<number, { r: number; g: number; b: number; n: number }>();
    for (let i = 0; i < px.length; i += 4) {
      const r = px[i] ?? 0;
      const g = px[i + 1] ?? 0;
      const b = px[i + 2] ?? 0;
      const key = ((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5);
      const e = buckets.get(key) ?? { r: 0, g: 0, b: 0, n: 0 };
      e.r += r;
      e.g += g;
      e.b += b;
      e.n += 1;
      buckets.set(key, e);
    }
    const total = size * size;
    const colors = [...buckets.values()]
      .sort((a, b) => b.n - a.n)
      .slice(0, 5)
      .map((e) => ({ hex: toHex(e.r / e.n, e.g / e.n, e.b / e.n), weight: e.n / total }));
    const vivid =
      [...buckets.values()]
        .filter((e) => e.n / total > 0.02)
        .map((e) => [e.r / e.n, e.g / e.n, e.b / e.n] as const)
        .sort((a, b) => sat(b) - sat(a))[0] ?? ([128, 128, 128] as const);
    return { colors, accent: readable(vivid) };
  } catch {
    return null;
  }
}

const toHex = (r: number, g: number, b: number) =>
  `#${[r, g, b].map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
const sat = ([r, g, b]: readonly [number, number, number]) => Math.max(r, g, b) - Math.min(r, g, b);

/** The color at 72 % lightness (HSL), readable on dark backgrounds, as hex. */
function readable([r, g, b]: readonly [number, number, number]): string {
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  const l = (max + min) / 2;
  const d = max - min;
  const s = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  let h = 0;
  if (d !== 0) {
    const rr = r / 255;
    const gg = g / 255;
    const bb = b / 255;
    if (max === rr) h = ((gg - bb) / d) % 6;
    else if (max === gg) h = (bb - rr) / d + 2;
    else h = (rr - gg) / d + 4;
  }
  const hue = (h * 60 + 360) % 360;
  // Back to RGB at lightness 0.72 (hex, like the desktop's palette).
  const sl = Math.min(s, 0.8);
  const c = (1 - Math.abs(2 * 0.72 - 1)) * sl;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = 0.72 - c / 2;
  const [r1, g1, b1] =
    hue < 60
      ? [c, x, 0]
      : hue < 120
        ? [x, c, 0]
        : hue < 180
          ? [0, c, x]
          : hue < 240
            ? [0, x, c]
            : hue < 300
              ? [x, 0, c]
              : [c, 0, x];
  return toHex((r1 + m) * 255, (g1 + m) * 255, (b1 + m) * 255);
}
