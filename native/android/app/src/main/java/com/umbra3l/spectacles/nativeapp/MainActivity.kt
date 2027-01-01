package com.umbra3l.spectacles.nativeapp

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import com.umbra3l.spectacles.nativeapp.ui.theme.SpectaclesTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Preview build: allows chrome://inspect over USB (adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>).
        WebView.setWebContentsDebuggingEnabled(true)
        val core = CoreHolder(applicationContext)
        val themeSetting = ThemeSetting(applicationContext)
        setContent {
            val dark = when (themeSetting.mode) {
                ThemeMode.Auto -> isSystemInDarkTheme()
                ThemeMode.Light -> false
                ThemeMode.Dark -> true
            }
            SpectaclesTheme(darkTheme = dark) {
                LibraryApp(core, themeSetting)
            }
        }
    }
}
