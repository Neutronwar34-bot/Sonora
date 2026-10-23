package app.sonora.player

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.speech.tts.TextToSpeech
import java.util.Locale
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.media.app.NotificationCompat.MediaStyle

/**
 * Keeps Sonora playing with the screen off (T4.4) and shows the media
 * notification and lock-screen controls (T4.5). The Rust engine stays the
 * source of truth: this service only mirrors its state and forwards
 * buttons, headphone keys, audio focus and "becoming noisy" to it.
 */
class PlaybackService : Service() {
  private lateinit var session: MediaSessionCompat
  private var audioManager: AudioManager? = null
  private var focusRequest: AudioFocusRequest? = null
  private var noisyRegistered = false
  private var foreground = false
  private val handler = Handler(Looper.getMainLooper())

  /** Paused for a long time: let Android reclaim the app (the notification stays). */
  private val leaveForeground = Runnable {
    if (current?.playing != true) {
      stopForeground(STOP_FOREGROUND_DETACH)
      foreground = false
    }
  }

  private val noisy = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      // Headphones unplugged: pause instead of playing out loud.
      if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
        SonoraNative.send(SonoraNative.PAUSE)
      }
    }
  }

  /** Paused by a short focus loss (a call, an assistant): resume after it. */
  private var pausedByFocus = false

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
        if (current?.playing == true) pausedByFocus = true
        SonoraNative.send(SonoraNative.PAUSE)
      }
      AudioManager.AUDIOFOCUS_LOSS -> {
        // Another app took over: stay paused, and ask again on the next play.
        pausedByFocus = false
        focusRequest = null
        SonoraNative.send(SonoraNative.PAUSE)
      }
      AudioManager.AUDIOFOCUS_GAIN -> {
        if (pausedByFocus) SonoraNative.send(SonoraNative.PLAY)
        pausedByFocus = false
      }
    }
  }

  /**
   * Bluetooth or wired headphones came or went: AAudio streams stay bound to
   * the old device, so Rust reopens its output on the new route. Debounced:
   * a Bluetooth connection reports several devices in a row.
   */
  private val routeChanged = Runnable { SonoraNative.send(SonoraNative.ROUTE_CHANGED) }

  private val deviceCallback = object : AudioDeviceCallback() {
    override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) = onRoute(added)
    override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) = onRoute(removed)

    private fun onRoute(devices: Array<out AudioDeviceInfo>) {
      if (current == null || devices.none { it.isSink && isHeadphones(it.type) }) return
      handler.removeCallbacks(routeChanged)
      handler.postDelayed(routeChanged, ROUTE_SETTLE_MS)
    }
  }

  private fun isHeadphones(type: Int): Boolean = when (type) {
    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
    AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET,
    AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_DEVICE -> true
    else -> Build.VERSION.SDK_INT >= 31 && (
      type == AudioDeviceInfo.TYPE_BLE_HEADSET || type == AudioDeviceInfo.TYPE_BLE_SPEAKER
    )
  }

  override fun onCreate() {
    super.onCreate()
    instance = this
    audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager
    audioManager?.registerAudioDeviceCallback(deviceCallback, handler)
    val channel = NotificationChannel(CHANNEL, getString(R.string.app_name), NotificationManager.IMPORTANCE_LOW)
    channel.setShowBadge(false)
    (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).createNotificationChannel(channel)
    session = MediaSessionCompat(this, "Sonora").apply {
      setCallback(object : MediaSessionCompat.Callback() {
        override fun onPlay() = userCommand(SonoraNative.PLAY, loads = true)
        override fun onPause() = userCommand(SonoraNative.PAUSE, loads = false)
        override fun onSkipToNext() = userCommand(SonoraNative.NEXT, loads = true)
        override fun onSkipToPrevious() = userCommand(SonoraNative.PREVIOUS, loads = true)
        override fun onSeekTo(pos: Long) {
          SonoraNative.send(SonoraNative.SEEK, pos)
        }
        override fun onCustomAction(action: String, extras: android.os.Bundle?) {
          if (action == ACTION_LIKE) SonoraNative.send(SonoraNative.LIKE)
        }
      })
      isActive = true
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      ACTION_TOGGLE -> userCommand(SonoraNative.TOGGLE, loads = current?.playing != true)
      ACTION_NEXT -> userCommand(SonoraNative.NEXT, loads = true)
      ACTION_PREVIOUS -> userCommand(SonoraNative.PREVIOUS, loads = true)
      ACTION_LIKE -> userCommand(SonoraNative.LIKE, loads = false)
      // Started by the widget or by Rust: the notification must show at once.
      else -> render(current ?: placeholder())
    }
    return START_NOT_STICKY
  }

  private fun placeholder() = State(
    getString(R.string.app_name), "", "", 0, 0, playing = false, loading = false,
    liked = false, artPath = null,
  )

  /**
   * A button of the notification, lock screen, headphones or widget. Shows
   * "Loading..." at once when it starts playback (resuming after a long
   * pause can take a moment); Rust's next update replaces it. If there is no
   * player (Android closed the paused app), offers to open Sonora.
   */
  private fun userCommand(code: Int, loads: Boolean) {
    // Playing from a button: hold the audio focus before Rust starts.
    if (code == SonoraNative.PLAY || code == SonoraNative.TOGGLE || loads) {
      requestFocus()
    }
    if (loads) {
      val s = (current ?: placeholder()).copy(playing = true, loading = true)
      current = s
      render(s)
    }
    if (!SonoraNative.send(code)) {
      showOpenApp()
    } else if (!loads) {
      render(current ?: placeholder())
    }
  }

  /** No player to talk to: a notification that opens the app. */
  private fun showOpenApp() {
    val s = (current ?: placeholder()).copy(playing = false, loading = false)
    current = s
    startAsForeground(buildNotification(s, null, getString(R.string.tap_to_open)))
    stopForeground(STOP_FOREGROUND_DETACH)
    foreground = false
    SonoraWidget.refresh(this, s, null)
  }

  private fun startAsForeground(notification: Notification) {
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
      foreground = true
    } catch (e: RuntimeException) {
      // Android may refuse from the background: the notification still shows.
      (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
        .notify(NOTIFICATION_ID, notification)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onDestroy() {
    handler.removeCallbacks(leaveForeground)
    abandonFocus()
    if (noisyRegistered) {
      unregisterReceiver(noisy)
      noisyRegistered = false
    }
    session.release()
    audioManager?.unregisterAudioDeviceCallback(deviceCallback)
    handler.removeCallbacks(routeChanged)
    instance = null
    super.onDestroy()
  }

  private fun requestFocus() {
    val am = audioManager ?: return
    if (focusRequest != null) return
    val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_MEDIA)
          .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
          .build()
      )
      // Ducking for notifications is left to the system.
      .setWillPauseWhenDucked(false)
      // On the main thread explicitly: Rust calls in from its own thread.
      .setOnAudioFocusChangeListener(focusListener, handler)
      .build()
    // Only a granted request is kept; a failed one is asked again next time.
    if (am.requestAudioFocus(req) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
      focusRequest = req
    }
  }

  private fun abandonFocus() {
    val req = focusRequest ?: return
    audioManager?.abandonAudioFocusRequest(req)
    focusRequest = null
  }

  private fun intentFor(action: String, code: Int): PendingIntent =
    PendingIntent.getService(
      this, code, Intent(this, PlaybackService::class.java).setAction(action),
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

  private fun render(s: State) {
    val art: Bitmap? = s.artPath?.let { runCatching { BitmapFactory.decodeFile(it) }.getOrNull() }
    session.setMetadata(
      MediaMetadataCompat.Builder()
        .putString(MediaMetadataCompat.METADATA_KEY_TITLE, s.title)
        .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, s.artist)
        .putString(MediaMetadataCompat.METADATA_KEY_ALBUM, s.album)
        .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, s.durationMs)
        .apply { art?.let { putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, it) } }
        .build()
    )
    session.setPlaybackState(
      PlaybackStateCompat.Builder()
        .setActions(
          PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or
            PlaybackStateCompat.ACTION_PLAY_PAUSE or PlaybackStateCompat.ACTION_SKIP_TO_NEXT or
            PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or PlaybackStateCompat.ACTION_SEEK_TO
        )
        .addCustomAction(
          ACTION_LIKE, getString(if (s.liked) R.string.unlike else R.string.like),
          if (s.liked) android.R.drawable.star_big_on else android.R.drawable.star_big_off
        )
        .setState(
          when {
            s.loading -> PlaybackStateCompat.STATE_BUFFERING
            s.playing -> PlaybackStateCompat.STATE_PLAYING
            else -> PlaybackStateCompat.STATE_PAUSED
          },
          s.positionMs, if (s.playing && !s.loading) 1f else 0f
        )
        .build()
    )
    val status = if (s.loading) getString(R.string.loading) else null
    val notification = buildNotification(s, art, status)
    if (s.playing) {
      handler.removeCallbacks(leaveForeground)
      requestFocus()
      if (!noisyRegistered) {
        ContextCompat.registerReceiver(
          this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
          ContextCompat.RECEIVER_NOT_EXPORTED
        )
        noisyRegistered = true
      }
      startAsForeground(notification)
    } else if (foreground) {
      // Paused: stay in the foreground a while, so play works at once
      // after a pause; then Android may reclaim the app.
      startAsForeground(notification)
      handler.removeCallbacks(leaveForeground)
      handler.postDelayed(leaveForeground, PAUSED_KEEP_MS)
    } else {
      (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(NOTIFICATION_ID, notification)
    }
    SonoraWidget.refresh(this, s, art)
  }

  /** The cover's average color, a little darker so white text stays readable. */
  private fun averageColor(art: Bitmap): Int {
    val px = Bitmap.createScaledBitmap(art, 1, 1, true).getPixel(0, 0)
    val r = (android.graphics.Color.red(px) * 0.7).toInt()
    val g = (android.graphics.Color.green(px) * 0.7).toInt()
    val b = (android.graphics.Color.blue(px) * 0.7).toInt()
    return android.graphics.Color.rgb(r, g, b)
  }

  /** The media notification; `status` replaces the artist line. */
  private fun buildNotification(s: State, art: Bitmap?, status: String?): Notification {
    val open = PendingIntent.getActivity(
      this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
      PendingIntent.FLAG_IMMUTABLE
    )
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(s.title)
      .setContentText(status ?: s.artist)
      .setLargeIcon(art)
      .apply {
        // Tinted with the cover's color (older Android shows it; 13+ draws its own player).
        art?.let { setColor(averageColor(it)).setColorized(true) }
      }
      .setContentIntent(open)
      .setOnlyAlertOnce(true)
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .addAction(android.R.drawable.ic_media_previous, getString(R.string.previous), intentFor(ACTION_PREVIOUS, 1))
      .addAction(
        if (s.playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
        getString(if (s.playing) R.string.pause else R.string.play), intentFor(ACTION_TOGGLE, 2)
      )
      .addAction(android.R.drawable.ic_media_next, getString(R.string.next), intentFor(ACTION_NEXT, 3))
      .setStyle(MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
      .build()
  }

  data class State(
    val title: String,
    val artist: String,
    val album: String,
    val durationMs: Long,
    val positionMs: Long,
    val playing: Boolean,
    val loading: Boolean,
    val liked: Boolean,
    val artPath: String?,
  )

  companion object {
    const val CHANNEL = "sonora.playback"
    const val NOTIFICATION_ID = 7
    const val ACTION_TOGGLE = "app.sonora.player.TOGGLE"
    const val ACTION_NEXT = "app.sonora.player.NEXT"
    const val ACTION_PREVIOUS = "app.sonora.player.PREVIOUS"
    const val ACTION_LIKE = "app.sonora.player.LIKE"
    /** How long a paused player keeps the service in the foreground. */
    const val PAUSED_KEEP_MS = 30L * 60 * 1000
    // Wait for a new audio route to settle before reopening the output.
    const val ROUTE_SETTLE_MS = 800L

    @Volatile var instance: PlaybackService? = null
    @Volatile var current: State? = null

    /**
     * Called from Rust (JNI) with a downloaded update: opens Android's
     * installer. Without permission to install apps from Sonora, opens that
     * setting instead and returns false (the update is tried again after).
     */
    @JvmStatic
    fun installApk(context: Context, path: String): Boolean {
      val app = context.applicationContext
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
        !app.packageManager.canRequestPackageInstalls()
      ) {
        val settings = Intent(
          android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
          android.net.Uri.parse("package:" + app.packageName)
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        app.startActivity(settings)
        return false
      }
      val uri = androidx.core.content.FileProvider.getUriForFile(
        app, app.packageName + ".fileprovider", java.io.File(path)
      )
      val install = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      app.startActivity(install)
      return true
    }

    /** The DJ's voice: the WebView has no speech synthesis on Android. */
    @Volatile private var tts: TextToSpeech? = null

    /**
     * Called from Rust (JNI): says `text` (the DJ between songs), replacing
     * anything it was still saying.
     */
    @JvmStatic
    fun speak(context: Context, text: String, spanish: Boolean) {
      val app = context.applicationContext
      Handler(Looper.getMainLooper()).post {
        // The phone's own region first (es-CO, es-MX...), Spain otherwise.
        val here = Locale.getDefault()
        val locale = when {
          !spanish -> Locale.US
          here.language == "es" -> here
          else -> Locale("es", "US")
        }
        val ready = tts
        if (ready != null) {
          say(ready, locale, text)
        } else {
          var created: TextToSpeech? = null
          created = TextToSpeech(app) { status ->
            if (status == TextToSpeech.SUCCESS) created?.let { say(it, locale, text) }
          }
          tts = created
        }
      }
    }

    /**
     * Speaks with the most natural installed voice for the language: the
     * phone's region first, then the highest quality (Google's "network"
     * voices sound much more human than the default one).
     */
    private fun say(engine: TextToSpeech, locale: Locale, text: String) {
      val best = try {
        engine.voices
          ?.filter {
            it.locale.language == locale.language &&
              !it.features.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED)
          }
          ?.sortedWith(
            compareByDescending<android.speech.tts.Voice> { it.locale.country == locale.country }
              .thenByDescending { it.quality }
              .thenBy { it.latency }
          )
          ?.firstOrNull()
      } catch (_: Exception) {
        null
      }
      if (best != null) engine.voice = best else engine.language = locale
      engine.setSpeechRate(1.0f)
      engine.setPitch(1.0f)
      engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, "sonora-dj")
    }

    /**
     * Called from Rust (JNI) on every track or play/pause change. Starts the
     * service when playback starts; `title` empty clears everything.
     */
    @JvmStatic
    fun update(
      context: Context,
      title: String,
      artist: String,
      album: String,
      durationMs: Long,
      positionMs: Long,
      playing: Boolean,
      loading: Boolean,
      liked: Boolean,
      artPath: String?,
    ) {
      if (title.isEmpty()) {
        current = null
        instance?.let {
          it.stopForeground(STOP_FOREGROUND_REMOVE)
          it.stopSelf()
        }
        SonoraWidget.refresh(context, null, null)
        return
      }
      val s = State(title, artist, album, durationMs, positionMs, playing, loading, liked, artPath)
      current = s
      val running = instance
      if (running != null) {
        running.render(s)
      } else if (playing) {
        ContextCompat.startForegroundService(context, Intent(context, PlaybackService::class.java))
      } else {
        SonoraWidget.refresh(context, s, null)
      }
    }
  }
}
