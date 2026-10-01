package app.sonora.player

/**
 * Bridge to the Rust player (src-tauri/src/android_media.rs). Commands from
 * the notification, the lock screen, headphones, widgets and audio focus
 * go to [command]; Rust calls [PlaybackService.update] with what plays.
 */
object SonoraNative {
  const val PLAY = 1
  const val PAUSE = 2
  const val TOGGLE = 3
  const val NEXT = 4
  const val PREVIOUS = 5
  const val SEEK = 6
  const val LIKE = 7
  const val ROUTE_CHANGED = 8

  /** True when the player received it. */
  @JvmStatic external fun command(code: Int, arg: Long): Boolean

  /**
   * Sends a command. False when there is no player to receive it: Android
   * closed the app while it was paused (the native library loads with the
   * activity) or it is still starting.
   */
  fun send(code: Int, arg: Long = 0): Boolean =
    try {
      command(code, arg)
    } catch (e: UnsatisfiedLinkError) {
      false
    }
}
