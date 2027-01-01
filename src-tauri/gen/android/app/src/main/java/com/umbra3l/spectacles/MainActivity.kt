package com.umbra3l.spectacles

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  // Back is routed to the JS dismiss stack (event `spectacles-back`) instead of finishing
  // the activity. At the root screen JS calls the `exit_app` command.
  private val backCallback = object : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() {
      val view = webView
      if (view == null) {
        fallBackToSystemBack()
        return
      }
      view.evaluateJavascript(EMIT_BACK_SCRIPT) { result ->
        // `false`/`null` means the Tauri JS bridge is not ready yet (webview still loading,
        // or on an error page); use the system back behavior so back never traps the user.
        if (result != "true") fallBackToSystemBack()
      }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    onBackPressedDispatcher.addCallback(this, backCallback)
    // Android 15+ draws edge-to-edge; pad the WebView container so content, the
    // reader bar and the keyboard do not overlap the status/navigation bars.
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
      insets
    }
    ViewCompat.requestApplyInsets(content)
    requestLocalNetworkPermission()
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
  }

  override fun onDestroy() {
    webView = null
    super.onDestroy()
  }

  private fun fallBackToSystemBack() {
    backCallback.isEnabled = false
    onBackPressedDispatcher.onBackPressed()
    backCallback.isEnabled = true
  }

  private fun requestLocalNetworkPermission() {
    // Android 17+ blocks Wi-Fi/LAN traffic (outside loopback) until this is granted.
    if (Build.VERSION.SDK_INT >= 37 &&
      ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_LOCAL_NETWORK) !=
        PackageManager.PERMISSION_GRANTED
    ) {
      ActivityCompat.requestPermissions(
        this,
        arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK),
        LOCAL_NETWORK_REQUEST_CODE
      )
    }
  }

  companion object {
    private const val LOCAL_NETWORK_REQUEST_CODE = 4107

    // Tauri exposes no Kotlin event API, so emit through its event plugin over the standard
    // IPC bridge. Returns JS `true` once the bridge exists, `false` otherwise.
    private val EMIT_BACK_SCRIPT = """
      (function() {
        try {
          var tauri = window.__TAURI_INTERNALS__;
          if (tauri && typeof tauri.invoke === 'function') {
            tauri.invoke('plugin:event|emit', { event: 'spectacles-back', payload: null }).catch(function() {});
            return true;
          }
        } catch (error) {}
        return false;
      })()
    """.trimIndent()
  }
}
