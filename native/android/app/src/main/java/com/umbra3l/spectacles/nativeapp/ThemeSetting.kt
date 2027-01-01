package com.umbra3l.spectacles.nativeapp

import android.content.Context
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

enum class ThemeMode(val key: String, val label: String) {
    Auto("auto", "Auto"),
    Light("light", "Light"),
    Dark("dark", "Dark");

    companion object {
        fun fromKey(value: String?): ThemeMode = entries.firstOrNull { it.key == value } ?: Auto
    }
}

private const val THEME_MODE_KEY = "theme_mode"

/** App theme choice persisted in the same `native_prefs` file as sync settings. */
@Stable
class ThemeSetting(context: Context) {
    private val prefs = context.applicationContext
        .getSharedPreferences("native_prefs", Context.MODE_PRIVATE)

    var mode by mutableStateOf(ThemeMode.fromKey(prefs.getString(THEME_MODE_KEY, null)))
        private set

    fun set(next: ThemeMode) {
        mode = next
        prefs.edit().putString(THEME_MODE_KEY, next.key).apply()
    }
}
