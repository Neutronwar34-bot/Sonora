// Where Sonora runs. Phones have one window, no global shortcuts, no Discord
// and no updater; accounts that need a sign-in window are connected on the
// PC and reach the phone through the Sonora cloud.

/** The web version (`pnpm build:web`): a browser tab, no Rust (see web/). */
export const isWeb = import.meta.env.MODE === "web";

/** True on Android (the app, not a narrow desktop window). */
export const isAndroid =
  // Set by `tauri android build`: the APK never depends on the user agent.
  import.meta.env.TAURI_ENV_PLATFORM === "android" ||
  (typeof navigator !== "undefined" && /android/i.test(navigator.userAgent));

/**
 * A click made with a finger (or on the phone layout): one tap should act,
 * like Spotify on phones, instead of the desktop's select-then-double-click.
 */
export function isTap(e: MouseEvent): boolean {
  const type = (e as PointerEvent).pointerType;
  return type === "touch" || type === "pen" || document.documentElement.hasAttribute("data-mobile");
}
