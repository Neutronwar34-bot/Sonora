// Where Sonora runs. Phones have one window, no global shortcuts, no Discord
// and no updater; accounts that need a sign-in window are connected on the
// PC and reach the phone through the Sonora cloud.

/** True on Android (the app, not a narrow desktop window). */
export const isAndroid = typeof navigator !== "undefined" && /android/i.test(navigator.userAgent);
