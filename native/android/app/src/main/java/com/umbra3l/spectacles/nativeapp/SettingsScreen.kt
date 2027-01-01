package com.umbra3l.spectacles.nativeapp

import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

@Composable
fun SettingsScreen(
    themeSetting: ThemeSetting,
    syncConfigured: Boolean,
    onBack: () -> Unit,
    onOpenSync: () -> Unit,
) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    val context = LocalContext.current
    val versionName = remember {
        runCatching {
            val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                context.packageManager.getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getPackageInfo(context.packageName, 0)
            }
            info.versionName
        }.getOrNull()?.takeIf { it.isNotBlank() } ?: "0.1.0-native"
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas)
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, top = 10.dp, bottom = 28.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            BackButton(onBack)
            Spacer(Modifier.width(8.dp))
            Text(text = "Settings", style = StillwaterType.title, color = colors.ink)
        }
        Spacer(Modifier.height(22.dp))

        SettingsLabel(text = "Appearance")
        Spacer(Modifier.height(8.dp))
        ThemeSelector(current = themeSetting.mode, onSelect = { themeSetting.set(it) })
        Spacer(Modifier.height(24.dp))

        SettingsLabel(text = "Sync")
        Spacer(Modifier.height(8.dp))
        val rowShape = RoundedCornerShape(14.dp)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(rowShape)
                .background(colors.surface)
                .border(1.dp, colors.lineStrong, rowShape)
                .clickable(role = Role.Button, onClick = onOpenSync)
                .heightIn(min = 56.dp)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(text = "Sync & account", style = StillwaterType.button, color = colors.ink)
                Spacer(Modifier.height(2.dp))
                Text(
                    text = if (syncConfigured) {
                        "Signed in — syncing your library"
                    } else {
                        "Sign in to sync your library across devices"
                    },
                    style = StillwaterType.meta,
                    color = colors.ink2,
                )
            }
            Spacer(Modifier.width(8.dp))
            ChevronRightGlyph(color = colors.ink2, modifier = Modifier.size(12.dp))
        }
        Spacer(Modifier.height(28.dp))

        Text(text = "Spectacles Native preview", style = StillwaterType.count, color = colors.ink3)
        Text(
            text = "Version $versionName · arm64",
            style = StillwaterType.meta,
            color = colors.ink3,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}

@Composable
private fun SettingsLabel(text: String) {
    val colors = Stillwater.colors
    Text(text = text.uppercase(), style = StillwaterType.meta, color = colors.ink3)
}

@Composable
private fun ThemeSelector(current: ThemeMode, onSelect: (ThemeMode) -> Unit) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        ThemeMode.entries.forEach { mode ->
            val selectedMode = mode == current
            val segmentShape = RoundedCornerShape(10.dp)
            Box(
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .clip(segmentShape)
                    .background(if (selectedMode) colors.accent else Color.Transparent)
                    .clickable(role = Role.Button, onClick = { onSelect(mode) })
                    .semantics(mergeDescendants = true) {
                        contentDescription = mode.label
                        selected = selectedMode
                    },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = mode.label,
                    style = StillwaterType.button,
                    color = if (selectedMode) colors.onAccent else colors.ink2,
                )
            }
        }
    }
}
