package com.umbra3l.spectacles.nativeapp.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.nativeapp.R

/**
 * Stillwater design tokens, mirrored from `src/app.css` so the native app and the
 * web/Tauri app read as one product.
 */
@Immutable
data class StillwaterColors(
    val canvas: Color,
    val surface: Color,
    val raised: Color,
    val sunken: Color,
    val ink: Color,
    val ink2: Color,
    val ink3: Color,
    val accent: Color,
    val accentStrong: Color,
    val accentSoft: Color,
    val onAccent: Color,
    val highlight: Color,
    val danger: Color,
    val line: Color,
    val lineStrong: Color,
    val coverShadow: Color,
    val isDark: Boolean,
)

val LightStillwater = StillwaterColors(
    canvas = Color(0xFFEEF0EE),
    surface = Color(0xFFF8FAF8),
    raised = Color(0xFFFFFFFF),
    sunken = Color(0xFFE4E8E5),
    ink = Color(0xFF1B211E),
    ink2 = Color(0xFF55605B),
    ink3 = Color(0xFF7D8781),
    accent = Color(0xFF0E6F5C),
    accentStrong = Color(0xFF0A5A4B),
    accentSoft = Color(0xFFDCEBE5),
    onAccent = Color(0xFFFFFFFF),
    highlight = Color(0xFFF2C14E),
    danger = Color(0xFFB3372E),
    line = Color(0x1A1B211E),
    lineStrong = Color(0x2E1B211E),
    coverShadow = Color(0x38141A17),
    isDark = false,
)

val DarkStillwater = StillwaterColors(
    canvas = Color(0xFF14171A),
    surface = Color(0xFF1B1F23),
    raised = Color(0xFF23282D),
    sunken = Color(0xFF101316),
    ink = Color(0xFFE8EBE9),
    ink2 = Color(0xFFA3ADA8),
    ink3 = Color(0xFF78827D),
    accent = Color(0xFF4CC5A1),
    accentStrong = Color(0xFF6CD4B5),
    accentSoft = Color(0xFF1D322C),
    onAccent = Color(0xFF0C1F19),
    highlight = Color(0xFFD9A83C),
    danger = Color(0xFFE57368),
    line = Color(0x1CE8EBE9),
    lineStrong = Color(0x33E8EBE9),
    coverShadow = Color(0x8C000000),
    isDark = true,
)

val LocalStillwaterColors = staticCompositionLocalOf { LightStillwater }

object Stillwater {
    val colors: StillwaterColors
        @Composable
        @ReadOnlyComposable
        get() = LocalStillwaterColors.current
}

val Manrope = FontFamily(
    Font(R.font.manrope, FontWeight.Normal),
    Font(R.font.manrope, FontWeight.Medium),
    Font(R.font.manrope, FontWeight.SemiBold),
    Font(R.font.manrope, FontWeight.Bold),
    Font(R.font.manrope, FontWeight.ExtraBold),
)

val SourceSerif = FontFamily(
    Font(R.font.source_serif_4, FontWeight.Normal),
    Font(R.font.source_serif_4, FontWeight.SemiBold),
    Font(R.font.source_serif_4, FontWeight.Bold),
)

object StillwaterType {
    val title = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Bold,
        fontSize = 28.sp,
        lineHeight = 34.sp,
        letterSpacing = (-0.4).sp,
    )
    val section = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Bold,
        fontSize = 20.sp,
        lineHeight = 26.sp,
    )
    val body = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 21.sp,
    )
    val count = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Medium,
        fontSize = 12.sp,
        lineHeight = 16.sp,
    )
    val meta = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Medium,
        fontSize = 11.sp,
        lineHeight = 15.sp,
        letterSpacing = 0.2.sp,
    )
    val button = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.SemiBold,
        fontSize = 14.sp,
        lineHeight = 18.sp,
    )
    val bookTitle = TextStyle(
        fontFamily = SourceSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
        lineHeight = 19.sp,
    )
    val coverFormat = TextStyle(
        fontFamily = Manrope,
        fontWeight = FontWeight.Bold,
        fontSize = 10.sp,
        lineHeight = 12.sp,
        letterSpacing = 0.8.sp,
    )
    val emptyGlyph = TextStyle(
        fontFamily = SourceSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 28.sp,
        lineHeight = 32.sp,
    )

    fun coverTitle(size: TextUnit) = TextStyle(
        fontFamily = SourceSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = size,
        lineHeight = size * 1.22f,
    )
}

private val StillwaterTypography = Typography(
    headlineLarge = StillwaterType.title,
    titleLarge = StillwaterType.section,
    bodyLarge = StillwaterType.body,
    bodyMedium = StillwaterType.body,
    labelLarge = StillwaterType.button,
    labelMedium = StillwaterType.count,
    labelSmall = StillwaterType.meta,
)

@Composable
fun SpectaclesTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    val colors = if (darkTheme) DarkStillwater else LightStillwater
    val scheme = if (darkTheme) darkColorScheme(
        primary = colors.accent,
        onPrimary = colors.onAccent,
        primaryContainer = colors.accentSoft,
        onPrimaryContainer = colors.ink,
        secondary = colors.accent,
        onSecondary = colors.onAccent,
        secondaryContainer = colors.accentSoft,
        onSecondaryContainer = colors.ink,
        tertiary = colors.highlight,
        onTertiary = colors.ink,
        background = colors.canvas,
        onBackground = colors.ink,
        surface = colors.surface,
        onSurface = colors.ink,
        surfaceVariant = colors.raised,
        onSurfaceVariant = colors.ink2,
        surfaceContainer = colors.raised,
        surfaceContainerHigh = colors.raised,
        surfaceContainerHighest = colors.raised,
        surfaceContainerLow = colors.surface,
        surfaceContainerLowest = colors.surface,
        outline = colors.lineStrong,
        outlineVariant = colors.line,
        error = colors.danger,
        onError = Color(0xFF1B0D0B),
        inverseSurface = colors.ink,
        inverseOnSurface = colors.canvas,
        scrim = Color.Black,
    ) else lightColorScheme(
        primary = colors.accent,
        onPrimary = colors.onAccent,
        primaryContainer = colors.accentSoft,
        onPrimaryContainer = colors.ink,
        secondary = colors.accent,
        onSecondary = colors.onAccent,
        secondaryContainer = colors.accentSoft,
        onSecondaryContainer = colors.ink,
        tertiary = colors.highlight,
        onTertiary = colors.ink,
        background = colors.canvas,
        onBackground = colors.ink,
        surface = colors.surface,
        onSurface = colors.ink,
        surfaceVariant = colors.raised,
        onSurfaceVariant = colors.ink2,
        surfaceContainer = colors.raised,
        surfaceContainerHigh = colors.raised,
        surfaceContainerHighest = colors.raised,
        surfaceContainerLow = colors.surface,
        surfaceContainerLowest = colors.surface,
        outline = colors.lineStrong,
        outlineVariant = colors.line,
        error = colors.danger,
        onError = Color.White,
        inverseSurface = colors.ink,
        inverseOnSurface = colors.canvas,
        scrim = Color.Black,
    )

    CompositionLocalProvider(LocalStillwaterColors provides colors) {
        MaterialTheme(
            colorScheme = scheme,
            typography = StillwaterTypography,
            content = content,
        )
    }
}
