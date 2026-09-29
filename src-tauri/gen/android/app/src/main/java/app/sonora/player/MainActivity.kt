package app.sonora.player

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  /** System bars and cutouts in CSS pixels, as JSON for the page. */
  @Volatile private var insetsJson = "{\"top\":0,\"right\":0,\"bottom\":0,\"left\":0}"

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // The media notification (and its lock-screen controls) needs this on Android 13+.
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
      PackageManager.PERMISSION_GRANTED
    ) {
      ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
    }
  }

  /**
   * The app draws edge to edge, and Android's WebView often reports the
   * safe-area insets as 0: the page reads the real ones from here
   * (`window.SonoraInsets.get()`) and is told when they change.
   */
  override fun onWebViewCreate(webView: WebView) {
    webView.addJavascriptInterface(InsetsBridge(), "SonoraInsets")
    // Layouts are measured in CSS pixels: the phone's font size would only
    // enlarge the text and break them. Sonora has its own interface scale.
    webView.settings.textZoom = 100
    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val density = view.resources.displayMetrics.density
      insetsJson = "{\"top\":${bars.top / density},\"right\":${bars.right / density}," +
        "\"bottom\":${bars.bottom / density},\"left\":${bars.left / density}}"
      view.post {
        (view as WebView).evaluateJavascript(
          "window.dispatchEvent(new Event('sonora-insets'))",
          null
        )
      }
      insets
    }
    ViewCompat.requestApplyInsets(webView)
  }

  inner class InsetsBridge {
    @JavascriptInterface
    fun get(): String = insetsJson
  }
}
