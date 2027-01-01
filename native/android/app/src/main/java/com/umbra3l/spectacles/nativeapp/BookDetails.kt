package com.umbra3l.spectacles.nativeapp

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import java.util.Locale

/**
 * Book details bottom sheet: cover, facts, Read/Resume (or Download to read),
 * Share… for downloaded copies and Remove from library….
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BookDetailsSheet(
    book: Book,
    progress: Progress?,
    covers: CoverCache,
    downloading: Boolean,
    collectionPaths: List<String>,
    activeCollectionName: String?,
    inActiveCollection: Boolean,
    removeFromCollectionBusy: Boolean,
    onDismiss: () -> Unit,
    onRead: () -> Unit,
    onDownload: () -> Unit,
    onShare: () -> Unit,
    onRemove: () -> Unit,
    onAddToCollection: () -> Unit,
    onRemoveFromActiveCollection: () -> Unit,
) {
    val colors = Stillwater.colors
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val title = bookTitle(book)
    val percent = progress?.percent ?: 0.0
    val started = percent > 0.005

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.surface,
        contentColor = colors.ink,
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
        dragHandle = {
            Box(
                modifier = Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(width = 38.dp, height = 4.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(colors.lineStrong),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, top = 6.dp, bottom = 24.dp),
        ) {
            Row(verticalAlignment = Alignment.Top) {
                CoverArt(
                    book = book,
                    covers = covers,
                    modifier = Modifier.width(78.dp).aspectRatio(2f / 3f),
                    shape = RoundedCornerShape(10.dp),
                )
                Spacer(Modifier.width(14.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title,
                        style = StillwaterType.section,
                        color = colors.ink,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = "${formatName(book.format)} · ${formatBytes(book.size)}",
                        style = StillwaterType.meta,
                        color = colors.ink2,
                    )
                    if (!book.downloaded) {
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = "Available online · not downloaded",
                            style = StillwaterType.meta,
                            color = colors.ink3,
                        )
                    }
                }
                Spacer(Modifier.width(4.dp))
                GlyphButton(contentDescription = "Close book details", onClick = onDismiss) {
                    CloseGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
                }
            }

            if (started) {
                Spacer(Modifier.height(14.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    ReadingProgress(percent = percent, modifier = Modifier.weight(1f), height = 5.dp)
                    Spacer(Modifier.width(10.dp))
                    Text(
                        text = "${percentLabel(percent)} read",
                        style = StillwaterType.meta,
                        color = colors.ink2,
                    )
                }
            }

            Spacer(Modifier.height(16.dp))
            if (!book.downloaded || downloading) {
                Button(
                    onClick = onDownload,
                    enabled = !downloading,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    shape = RoundedCornerShape(999.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = colors.accent,
                        contentColor = colors.onAccent,
                        disabledContainerColor = colors.accent.copy(alpha = 0.6f),
                        disabledContentColor = colors.onAccent,
                    ),
                    contentPadding = PaddingValues(horizontal = 20.dp),
                ) {
                    if (downloading) {
                        CircularProgressIndicator(
                            color = colors.onAccent,
                            strokeWidth = 2.dp,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(text = "Downloading…", style = StillwaterType.button)
                    } else {
                        DownloadGlyph(color = colors.onAccent, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(text = "Download to read", style = StillwaterType.button)
                    }
                }
            } else {
                Button(
                    onClick = onRead,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    shape = RoundedCornerShape(999.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = colors.accent,
                        contentColor = colors.onAccent,
                    ),
                    contentPadding = PaddingValues(horizontal = 20.dp),
                ) {
                    PlayGlyph(color = colors.onAccent, modifier = Modifier.size(13.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(text = if (started) "Resume" else "Read", style = StillwaterType.button)
                }
            }

            Spacer(Modifier.height(10.dp))
            if (book.downloaded) {
                SheetAction(
                    label = "Share…",
                    onClick = onShare,
                    glyph = { color, modifier -> ShareGlyph(color = color, modifier = modifier) },
                )
                Spacer(Modifier.height(8.dp))
            }
            SheetAction(
                label = "Remove from library…",
                onClick = onRemove,
                danger = true,
                glyph = { color, modifier -> TrashGlyph(color = color, modifier = modifier) },
            )

            Spacer(Modifier.height(18.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Fact(
                    label = "Progress",
                    value = if (started) "${percentLabel(percent)} read" else "Not started",
                    modifier = Modifier.weight(1f),
                )
                Fact(
                    label = "Added",
                    value = formatAdded(book.addedAt),
                    modifier = Modifier.weight(1f),
                )
            }

            Spacer(Modifier.height(18.dp))
            Text(
                text = "COLLECTIONS",
                style = StillwaterType.meta.copy(letterSpacing = 0.8.sp),
                color = colors.ink3,
            )
            Spacer(Modifier.height(6.dp))
            Text(
                text = if (collectionPaths.isEmpty()) {
                    "Not in any folder"
                } else {
                    collectionPaths.joinToString(" · ")
                },
                style = StillwaterType.body,
                color = if (collectionPaths.isEmpty()) colors.ink3 else colors.ink,
            )
            Spacer(Modifier.height(10.dp))
            SheetAction(
                label = "Add to collection",
                onClick = onAddToCollection,
                glyph = { color, modifier -> FolderGlyph(color = color, modifier = modifier) },
            )
            if (activeCollectionName != null && inActiveCollection) {
                Spacer(Modifier.height(8.dp))
                SheetAction(
                    label = if (removeFromCollectionBusy) {
                        "Removing from $activeCollectionName…"
                    } else {
                        "Remove from $activeCollectionName"
                    },
                    onClick = onRemoveFromActiveCollection,
                    enabled = !removeFromCollectionBusy,
                    glyph = { color, modifier -> FolderGlyph(color = color, modifier = modifier) },
                )
            }
        }
    }
}

@Composable
fun SheetAction(
    label: String,
    onClick: () -> Unit,
    danger: Boolean = false,
    enabled: Boolean = true,
    glyph: @Composable (color: androidx.compose.ui.graphics.Color, modifier: Modifier) -> Unit,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    val foreground = when {
        !enabled -> colors.ink3
        danger -> colors.danger
        else -> colors.ink
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, if (danger) colors.danger.copy(alpha = 0.45f) else colors.lineStrong, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 44.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        glyph(foreground, Modifier.size(15.dp))
        Spacer(Modifier.width(8.dp))
        Text(text = label, style = StillwaterType.button, color = foreground)
    }
}

@Composable
private fun Fact(label: String, value: String, modifier: Modifier = Modifier) {
    val colors = Stillwater.colors
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .background(colors.canvas)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Text(
            text = label.uppercase(Locale.ROOT),
            style = StillwaterType.meta.copy(letterSpacing = 0.8.sp),
            color = colors.ink3,
        )
        Spacer(Modifier.height(2.dp))
        Text(
            text = value,
            style = StillwaterType.body,
            color = colors.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
