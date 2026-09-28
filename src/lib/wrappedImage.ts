// Wrapped cards as PNG (docs/specs/discovery.md): drawn on a canvas with the
// active theme's own colors and fonts, so every theme exports its own look.
// Only text and shapes: no cover images (they would taint the canvas).

export interface CardImage {
  eyebrow: string;
  title: string;
  value: string;
  lines: string[];
}

const W = 1080;
const H = 1350;
const PAD = 96;

/** Largest font size (from `max` down to `min`) at which `text` fits `width`. */
export function fitFontSize(
  measure: (size: number) => number,
  width: number,
  max: number,
  min: number,
): number {
  for (let size = max; size > min; size -= 4) {
    if (measure(size) <= width) return size;
  }
  return min;
}

function token(name: string, fallback: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v || fallback;
}

/** Draws a card and returns it as a PNG data URL. */
export async function renderCard(card: CardImage): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no 2d canvas");
  const bg = token("--bg", "#101010");
  const fg = token("--fg", "#ffffff");
  const muted = token("--fg-muted", "#aaaaaa");
  const accent = token("--accent", "#7c8cff");
  const display = token("--font-display", "sans-serif");
  const body = token("--font-body", "sans-serif");
  // Fonts of the theme may still be loading.
  await document.fonts?.ready;

  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);
  // One accent shape: a large circle bleeding off the top right corner.
  ctx.fillStyle = accent;
  ctx.globalAlpha = 0.9;
  ctx.beginPath();
  ctx.arc(W - 120, 140, 300, 0, Math.PI * 2);
  ctx.fill();
  ctx.globalAlpha = 1;

  ctx.textBaseline = "top";
  ctx.fillStyle = muted;
  ctx.font = `500 34px ${body}`;
  ctx.fillText(card.eyebrow, PAD, PAD);

  ctx.fillStyle = fg;
  const titleSize = fitFontSize(
    (s) => {
      ctx.font = `700 ${s}px ${display}`;
      return ctx.measureText(card.title).width;
    },
    W - PAD * 2,
    72,
    36,
  );
  ctx.font = `700 ${titleSize}px ${display}`;
  ctx.fillText(card.title, PAD, 420);

  const valueSize = fitFontSize(
    (s) => {
      ctx.font = `800 ${s}px ${display}`;
      return ctx.measureText(card.value).width;
    },
    W - PAD * 2,
    220,
    56,
  );
  ctx.fillStyle = accent;
  ctx.font = `800 ${valueSize}px ${display}`;
  ctx.fillText(card.value, PAD, 420 + titleSize + 32);

  ctx.fillStyle = fg;
  ctx.font = `400 40px ${body}`;
  let y = 420 + titleSize + valueSize + 96;
  for (const line of card.lines.slice(0, 6)) {
    let text = line;
    while (text.length > 4 && ctx.measureText(text).width > W - PAD * 2) {
      text = `${text.slice(0, -2)}…`;
    }
    ctx.fillText(text, PAD, y);
    y += 58;
  }

  ctx.fillStyle = muted;
  ctx.font = `500 30px ${body}`;
  ctx.fillText("Sonora", PAD, H - PAD - 30);
  return canvas.toDataURL("image/png");
}
