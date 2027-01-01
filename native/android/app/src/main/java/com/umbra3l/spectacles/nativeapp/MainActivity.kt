package com.umbra3l.spectacles.nativeapp

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import com.umbra3l.spectacles.nativeapp.ui.theme.SpectaclesTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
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
