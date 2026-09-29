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

  @JvmStatic external fun command(code: Int, arg: Long)

  /** Sends a command, ignoring a Rust side that is not loaded yet. */
  fun send(code: Int, arg: Long = 0) {
    try {
      command(code, arg)
    } catch (e: UnsatisfiedLinkError) {
      // The native library loads with the activity; nothing to control yet.
    }
  }
}
