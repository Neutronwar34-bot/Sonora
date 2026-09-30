package app.sonora.player

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.os.Build
import android.widget.RemoteViews

/**
 * Home-screen widgets (T4.6): small (cover, play/pause, next) and medium
 * (also title, artist, previous and like). They are refreshed by
 * [PlaybackService] when the player changes, never by polling.
 */
open class SonoraWidget : AppWidgetProvider() {
  open val layout: Int = R.layout.widget_small

  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    val s = PlaybackService.current
    for (id in ids) manager.updateAppWidget(id, views(context, layout, s, null))
  }

  companion object {
    private fun action(context: Context, action: String, code: Int): PendingIntent {
      val intent = Intent(context, PlaybackService::class.java).setAction(action)
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        PendingIntent.getForegroundService(context, 100 + code, intent, flags)
      } else {
        PendingIntent.getService(context, 100 + code, intent, flags)
      }
    }

    fun views(context: Context, layout: Int, s: PlaybackService.State?, art: Bitmap?): RemoteViews {
      val v = RemoteViews(context.packageName, layout)
      val open = PendingIntent.getActivity(
        context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
      )
      v.setOnClickPendingIntent(R.id.widget_root, open)
      v.setOnClickPendingIntent(R.id.widget_toggle, action(context, PlaybackService.ACTION_TOGGLE, 1))
      v.setOnClickPendingIntent(R.id.widget_next, action(context, PlaybackService.ACTION_NEXT, 2))
      v.setImageViewResource(
        R.id.widget_toggle,
        if (s?.playing == true) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play
      )
      if (art != null) {
        v.setImageViewBitmap(R.id.widget_cover, art)
      } else {
        v.setImageViewResource(R.id.widget_cover, R.mipmap.ic_launcher)
      }
      if (layout == R.layout.widget_medium) {
        v.setTextViewText(R.id.widget_title, s?.title ?: context.getString(R.string.app_name))
        v.setTextViewText(
          R.id.widget_artist,
          if (s?.loading == true) context.getString(R.string.loading) else s?.artist ?: ""
        )
        v.setOnClickPendingIntent(R.id.widget_previous, action(context, PlaybackService.ACTION_PREVIOUS, 3))
        v.setOnClickPendingIntent(R.id.widget_like, action(context, PlaybackService.ACTION_LIKE, 4))
        v.setImageViewResource(
          R.id.widget_like,
          if (s?.liked == true) android.R.drawable.star_big_on else android.R.drawable.star_big_off
        )
      }
      return v
    }

    /** Redraws every placed widget with the current state. */
    fun refresh(context: Context, s: PlaybackService.State?, art: Bitmap?) {
      val manager = AppWidgetManager.getInstance(context)
      for ((cls, layout) in listOf(
        SonoraWidget::class.java to R.layout.widget_small,
        SonoraWidgetMedium::class.java to R.layout.widget_medium,
      )) {
        val ids = manager.getAppWidgetIds(ComponentName(context, cls))
        if (ids.isNotEmpty()) manager.updateAppWidget(ids, views(context, layout, s, art))
      }
    }
  }
}

/** The medium widget (same logic, bigger layout). */
class SonoraWidgetMedium : SonoraWidget() {
  override val layout: Int = R.layout.widget_medium
}
