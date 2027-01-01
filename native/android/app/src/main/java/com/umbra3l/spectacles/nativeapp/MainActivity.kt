package com.umbra3l.spectacles.nativeapp

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import com.umbra3l.spectacles.nativeapp.ui.theme.SpectaclesTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val core = CoreHolder(applicationContext)
        setContent {
            SpectaclesTheme {
                LibraryApp(core)
            }
        }
    }
}
