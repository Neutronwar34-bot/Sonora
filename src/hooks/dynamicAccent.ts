// Dynamic accent for themes with `wantsPalette` (docs/themes/01-neo.md): the
// accent follows the cover of the track that's playing. The palette is
// computed and cached in Rust; here we only swap the CSS variables. Elements
// that use the accent transition their own color, so the change is smooth
// without animating a variable on the whole tree.
import { createEffect, on, onCleanup } from "solid-js";
import { fetchPalette } from "../lib/images";
import { forDarkSky, setPaletteColors } from "../stores/palette";
import { player } from "../stores/player";
import { activeTheme } from "../themes/registry";

const VARS = ["--accent", "--focus-ring"] as const;

/** Up to four cover colors as CSS variables too (`--palette-1`…). */
const COLOR_VARS = ["--palette-1", "--palette-2", "--palette-3", "--palette-4"] as const;

function clear(root: HTMLElement) {
  for (const v of VARS) root.style.removeProperty(v);
  for (const v of COLOR_VARS) root.style.removeProperty(v);
  setPaletteColors([]);
}

export function useDynamicAccent(root: HTMLElement = document.documentElement) {
  let seq = 0;
  createEffect(
    on(
      [
        () => activeTheme()?.manifest.wantsPalette ?? false,
        () => player.value?.current?.track.thumbnail?.url,
      ],
      ([wants, url]) => {
        const mine = ++seq;
        if (!wants || !url) {
          clear(root);
          return;
        }
        void fetchPalette(url).then((palette) => {
          if (mine !== seq) return;
          if (!palette?.accent) {
            clear(root);
            return;
          }
          for (const v of VARS) root.style.setProperty(v, palette.accent);
          const colors = palette.colors.slice(0, COLOR_VARS.length).map((c) => forDarkSky(c.hex));
          colors.forEach((c, i) => {
            const v = COLOR_VARS[i];
            if (v) root.style.setProperty(v, `#${c}`);
          });
          setPaletteColors(colors);
        });
      },
    ),
  );
  onCleanup(() => clear(root));
}
