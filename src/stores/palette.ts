// Colors of the playing cover for themes with `wantsPalette` (Aurora's sky,
// Neo's accent). Filled by `useDynamicAccent`; hex without "#", tuned to
// read well on a dark background.
import { createSignal } from "solid-js";

const [paletteColors, setPaletteColors] = createSignal<string[]>([]);

export { paletteColors, setPaletteColors };

function hexToHsl(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.replace("#", ""), 16);
  const r = ((n >> 16) & 255) / 255;
  const g = ((n >> 8) & 255) / 255;
  const b = (n & 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  const h =
    max === r
      ? ((g - b) / d + (g < b ? 6 : 0)) / 6
      : max === g
        ? ((b - r) / d + 2) / 6
        : ((r - g) / d + 4) / 6;
  return [h, s, l];
}

function hslToHex(h: number, s: number, l: number): string {
  const f = (n: number) => {
    const k = (n + h * 12) % 12;
    const a = s * Math.min(l, 1 - l);
    const v = l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(v * 255)
      .toString(16)
      .padStart(2, "0");
  };
  return `${f(0)}${f(8)}${f(4)}`;
}

/** A cover color made vivid enough for an aurora on a dark sky. */
export function forDarkSky(hex: string): string {
  const [h, s, l] = hexToHsl(hex);
  // Grey covers still get a hint of their hue instead of a dull glow.
  return hslToHex(h, Math.max(s, 0.5), Math.min(Math.max(l, 0.5), 0.62));
}
