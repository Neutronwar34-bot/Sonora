// Where Sonora runs. Phones have one window, no global shortcuts, no Discord
// and no updater; accounts that need a sign-in window are connected on the
// PC and reach the phone through the Sonora cloud.

/** True on Android (the app, not a narrow desktop window). */
export const isAndroid = typeof navigator !== "undefined" && /android/i.test(navigator.userAgent);

/**
 * A click made with a finger (or on the phone layout): one tap should act,
 * like Spotify on phones, instead of the desktop's select-then-double-click.
 */
export function isTap(e: MouseEvent): boolean {
  const type = (e as PointerEvent).pointerType;
  return type === "touch" || type === "pen" || document.documentElement.hasAttribute("data-mobile");
}
