// System bar sizes on Android. The app draws edge to edge and the WebView
// often reports `env(safe-area-inset-*)` as 0, so MainActivity.kt hands the
// real ones over (`window.SonoraInsets`); they become `--inset-*` variables.

type Insets = { top: number; right: number; bottom: number; left: number };

declare global {
  interface Window {
    SonoraInsets?: { get(): string };
  }
}

function apply() {
  const bridge = window.SonoraInsets;
  if (!bridge) return;
  try {
    const i = JSON.parse(bridge.get()) as Insets;
    const style = document.documentElement.style;
    for (const side of ["top", "right", "bottom", "left"] as const) {
      style.setProperty(`--inset-${side}`, `${Math.max(0, i[side] ?? 0)}px`);
    }
  } catch {
    // Keep the CSS fallbacks.
  }
}

/** Follows the system bars; returns a function that stops. */
export function watchInsets(): () => void {
  apply();
  window.addEventListener("sonora-insets", apply);
  window.addEventListener("resize", apply);
  return () => {
    window.removeEventListener("sonora-insets", apply);
    window.removeEventListener("resize", apply);
  };
}
