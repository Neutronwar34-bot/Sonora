// Dynamic accent for themes with `wantsPalette` (docs/themes/01-neo.md): the
// accent follows the cover of the track that's playing. The palette is
// computed and cached in Rust; here we only swap the CSS variables. Elements
// that use the accent transition their own color, so the change is smooth
// without animating a variable on the whole tree.
import { createEffect, on, onCleanup } from "solid-js";
import { fetchPalette } from "../lib/images";
import { player } from "../stores/player";
import { activeTheme } from "../themes/registry";

const VARS = ["--accent", "--focus-ring"] as const;

function clear(root: HTMLElement) {
  for (const v of VARS) root.style.removeProperty(v);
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
        });
      },
    ),
  );
  onCleanup(() => clear(root));
}
