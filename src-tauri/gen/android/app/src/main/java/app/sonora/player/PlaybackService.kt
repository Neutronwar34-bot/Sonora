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
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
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

  private val noisy = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      // Headphones unplugged: pause instead of playing out loud.
      if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
        SonoraNative.send(SonoraNative.PAUSE)
      }
    }
  }

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      AudioManager.AUDIOFOCUS_LOSS, AudioManager.AUDIOFOCUS_LOSS_TRANSIENT ->
        SonoraNative.send(SonoraNative.PAUSE)
    }
  }

  override fun onCreate() {
    super.onCreate()
    instance = this
    audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager
    val channel = NotificationChannel(CHANNEL, getString(R.string.app_name), NotificationManager.IMPORTANCE_LOW)
    channel.setShowBadge(false)
    (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).createNotificationChannel(channel)
    session = MediaSessionCompat(this, "Sonora").apply {
      setCallback(object : MediaSessionCompat.Callback() {
        override fun onPlay() = SonoraNative.send(SonoraNative.PLAY)
        override fun onPause() = SonoraNative.send(SonoraNative.PAUSE)
        override fun onSkipToNext() = SonoraNative.send(SonoraNative.NEXT)
        override fun onSkipToPrevious() = SonoraNative.send(SonoraNative.PREVIOUS)
        override fun onSeekTo(pos: Long) = SonoraNative.send(SonoraNative.SEEK, pos)
        override fun onCustomAction(action: String, extras: android.os.Bundle?) {
          if (action == ACTION_LIKE) SonoraNative.send(SonoraNative.LIKE)
        }
      })
      isActive = true
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      ACTION_TOGGLE -> SonoraNative.send(SonoraNative.TOGGLE)
      ACTION_NEXT -> SonoraNative.send(SonoraNative.NEXT)
      ACTION_PREVIOUS -> SonoraNative.send(SonoraNative.PREVIOUS)
      ACTION_LIKE -> SonoraNative.send(SonoraNative.LIKE)
    }
    current?.let { render(it) }
    return START_NOT_STICKY
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onDestroy() {
    abandonFocus()
    if (noisyRegistered) {
      unregisterReceiver(noisy)
      noisyRegistered = false
    }
    session.release()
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
      .setOnAudioFocusChangeListener(focusListener)
      .build()
    am.requestAudioFocus(req)
    focusRequest = req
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
          if (s.playing) PlaybackStateCompat.STATE_PLAYING else PlaybackStateCompat.STATE_PAUSED,
          s.positionMs, if (s.playing) 1f else 0f
        )
        .build()
    )
    val open = PendingIntent.getActivity(
      this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
      PendingIntent.FLAG_IMMUTABLE
    )
    val notification: Notification = NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(s.title)
      .setContentText(s.artist)
      .setLargeIcon(art)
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
    if (s.playing) {
      requestFocus()
      if (!noisyRegistered) {
        ContextCompat.registerReceiver(
          this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
          ContextCompat.RECEIVER_NOT_EXPORTED
        )
        noisyRegistered = true
      }
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } else {
      // Paused: the notification stays (swipeable), the service may stop.
      stopForeground(STOP_FOREGROUND_DETACH)
      (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(NOTIFICATION_ID, notification)
    }
    SonoraWidget.refresh(this, s, art)
  }

  data class State(
    val title: String,
    val artist: String,
    val album: String,
    val durationMs: Long,
    val positionMs: Long,
    val playing: Boolean,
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

    @Volatile var instance: PlaybackService? = null
    @Volatile var current: State? = null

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
      val s = State(title, artist, album, durationMs, positionMs, playing, liked, artPath)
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
