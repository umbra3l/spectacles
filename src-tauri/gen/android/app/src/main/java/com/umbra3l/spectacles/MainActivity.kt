package com.umbra3l.spectacles

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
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
  }
}
