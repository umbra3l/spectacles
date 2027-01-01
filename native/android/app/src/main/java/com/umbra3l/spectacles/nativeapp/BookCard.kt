package com.umbra3l.spectacles.nativeapp

import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * In-memory preview cache shared by the grid. A stored `null` means the core has
 * no preview for that book, so it is not asked again while the screen lives.
 */
@Stable
class CoverCache(private val core: CoreHolder) {
    private val images = mutableStateMapOf<String, ImageBitmap?>()

    fun get(hash: String): ImageBitmap? = images[hash]

    suspend fun load(hash: String) {
        if (images.containsKey(hash)) return
        val bitmap = withContext(Dispatchers.IO) {
            try {
                core.get().ensurePreview(hash)?.let(::decodePreview)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                null
            }
        }
        images[hash] = bitmap
    }
}

private fun decodePreview(dataUrl: String): ImageBitmap? {
    val comma = dataUrl.indexOf(',')
    if (!dataUrl.startsWith("data:image/") || comma < 0) return null
    return try {
        val bytes = Base64.decode(dataUrl.substring(comma + 1), Base64.DEFAULT)
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
    } catch (e: IllegalArgumentException) {
        null
    }
}

/** Cover preview with the shared generated fallback; used by grid, list, hero and details. */
@Composable
fun CoverArt(
    book: Book,
    covers: CoverCache,
    modifier: Modifier = Modifier,
    shape: RoundedCornerShape = RoundedCornerShape(10.dp),
    elevated: Boolean = true,
) {
    val colors = Stillwater.colors
    val title = bookTitle(book)
    val cloudOnly = !book.downloaded
    val image = if (cloudOnly) null else covers.get(book.hash)
    if (!cloudOnly) {
        LaunchedEffect(book.hash, book.downloaded) { covers.load(book.hash) }
    }
    Box(
        modifier = modifier
            .then(
                if (elevated) {
                    Modifier.shadow(
                        elevation = 8.dp,
                        shape = shape,
                        clip = false,
                        ambientColor = colors.coverShadow,
                        spotColor = colors.coverShadow,
                    )
                } else {
                    Modifier
                },
            )
            .clip(shape)
            .background(colors.raised),
    ) {
        if (image != null) {
            Image(
                bitmap = image,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            FallbackCover(title = title, format = book.format)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun BookCard(
    book: Book,
    progress: Progress?,
    covers: CoverCache,
    downloading: Boolean,
    selecting: Boolean,
    selected: Boolean,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onDownload: () -> Unit,
) {
    val colors = Stillwater.colors
    val title = bookTitle(book)
    val cloudOnly = !book.downloaded
    val isSelected = selecting && selected
    val shape = RoundedCornerShape(12.dp)

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .then(if (isSelected) Modifier.background(colors.accentSoft) else Modifier)
            .then(if (isSelected) Modifier.border(2.dp, colors.accent, shape) else Modifier)
            .combinedClickable(
                onClick = onClick,
                onLongClick = onLongClick,
                role = Role.Button,
                onClickLabel = when {
                    selecting && isSelected -> "Deselect"
                    selecting -> "Select"
                    else -> "Book details"
                },
                onLongClickLabel = "Select",
            )
            .padding(3.dp),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(2f / 3f),
            ) {
                CoverArt(
                    book = book,
                    covers = covers,
                    modifier = Modifier.fillMaxSize(),
                    shape = RoundedCornerShape(10.dp),
                )
                if (cloudOnly) {
                    DownloadBadge(
                        title = title,
                        busy = downloading,
                        onClick = onDownload,
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(6.dp),
                    )
                }
                if (selecting) {
                    SelectBadge(
                        checked = isSelected,
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .padding(6.dp),
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            Text(
                text = title,
                style = StillwaterType.bookTitle,
                color = colors.ink,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = "${formatName(book.format)} · ${formatBytes(book.size)}",
                style = StillwaterType.meta,
                color = colors.ink2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (progress != null && progress.percent > 0.0) {
                Spacer(Modifier.height(6.dp))
                ReadingProgress(progress.percent)
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun BookRow(
    book: Book,
    progress: Progress?,
    covers: CoverCache,
    downloading: Boolean,
    selecting: Boolean,
    selected: Boolean,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)?,
    onDownload: () -> Unit,
) {
    val colors = Stillwater.colors
    val title = bookTitle(book)
    val cloudOnly = !book.downloaded
    val isSelected = selecting && selected
    val shape = RoundedCornerShape(14.dp)

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(if (isSelected) colors.accentSoft else colors.surface)
            .border(if (isSelected) 2.dp else 1.dp, if (isSelected) colors.accent else colors.line, shape)
            .combinedClickable(
                onClick = onClick,
                onLongClick = onLongClick,
                role = Role.Button,
                onClickLabel = when {
                    selecting && isSelected -> "Deselect"
                    selecting -> "Select"
                    else -> "Book details"
                },
                onLongClickLabel = if (onLongClick != null) "Select" else null,
            )
            .padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(modifier = Modifier.width(46.dp).aspectRatio(2f / 3f)) {
            CoverArt(
                book = book,
                covers = covers,
                modifier = Modifier.fillMaxSize(),
                shape = RoundedCornerShape(6.dp),
                elevated = false,
            )
            if (cloudOnly) {
                DownloadBadge(
                    title = title,
                    busy = downloading,
                    onClick = onDownload,
                    size = 22.dp,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(2.dp),
                )
            }
            if (selecting) {
                SelectBadge(
                    checked = isSelected,
                    size = 20.dp,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(2.dp),
                )
            }
        }
        Spacer(Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = StillwaterType.bookTitle,
                color = colors.ink,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = "${formatName(book.format)} · ${formatBytes(book.size)}",
                style = StillwaterType.meta,
                color = colors.ink2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (progress != null && progress.percent > 0.0) {
                Spacer(Modifier.height(6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    ReadingProgress(percent = progress.percent, modifier = Modifier.weight(1f))
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = "${percentLabel(progress.percent)} read",
                        style = StillwaterType.meta,
                        color = colors.ink2,
                    )
                }
            }
        }
    }
}

@Composable
fun ReadingProgress(percent: Double, modifier: Modifier = Modifier, height: Dp = 3.dp) {
    val colors = Stillwater.colors
    val fraction = percent.coerceIn(0.0, 1.0).toFloat()
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .clip(RoundedCornerShape(2.dp))
            .background(colors.sunken),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth(fraction)
                .fillMaxHeight()
                .clip(RoundedCornerShape(2.dp))
                .background(colors.accent),
        )
    }
}

/** Selection checkbox drawn over a cover's top-left corner. */
@Composable
fun SelectBadge(checked: Boolean, modifier: Modifier = Modifier, size: Dp = 24.dp) {
    val colors = Stillwater.colors
    Box(
        modifier = modifier
            .size(size)
            .clip(CircleShape)
            .background(if (checked) colors.accent else colors.raised.copy(alpha = 0.92f))
            .border(1.5.dp, if (checked) colors.accent else colors.ink3, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        if (checked) {
            CheckGlyph(color = colors.onAccent, modifier = Modifier.size(size * 0.6f))
        }
    }
}

@Composable
private fun FallbackCover(title: String, format: String) {
    val gradient = when (format) {
        "epub" -> listOf(Color(0xFF2F6F5F), Color(0xFF1D4A3F))
        "pdf" -> listOf(Color(0xFF5A6B7D), Color(0xFF3D4A59))
        "markdown" -> listOf(Color(0xFFD9A83C), Color(0xFFB3801F))
        else -> listOf(Color(0xFF8A7A6A), Color(0xFF6A5C4E))
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Brush.linearGradient(gradient)),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(10.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = title,
                style = StillwaterType.coverTitle(coverTitleSize(title)),
                color = Color.White,
                maxLines = 5,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatBadge(format),
                style = StillwaterType.coverFormat,
                color = Color.White.copy(alpha = 0.82f),
            )
        }
    }
}

private fun coverTitleSize(title: String): TextUnit = when {
    title.length <= 12 -> 17.sp
    title.length <= 24 -> 15.sp
    title.length <= 44 -> 13.sp
    else -> 12.sp
}

@Composable
private fun DownloadBadge(
    title: String,
    busy: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 30.dp,
) {
    val colors = Stillwater.colors
    Box(
        modifier = modifier
            .size(size)
            .clip(CircleShape)
            .background(colors.raised.copy(alpha = 0.94f))
            .clickable(enabled = !busy, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = if (busy) "Downloading $title" else "Download $title"
            },
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = colors.accent,
                strokeWidth = 2.dp,
                modifier = Modifier.size(size * 0.46f),
            )
        } else {
            DownloadGlyph(color = colors.accent, modifier = Modifier.size(size * 0.53f))
        }
    }
}

fun bookTitle(book: Book): String =
    titleFromPath(book.path).ifBlank { "Cloud book ${book.hash.take(8)}" }

fun titleFromPath(path: String): String {
    val name = path.substringAfterLast('/').substringAfterLast('\\')
    val stem = name.substringBeforeLast('.', name)
    return stem.ifBlank { name }
}

fun formatName(format: String): String = when (format) {
    "epub" -> "EPUB"
    "pdf" -> "PDF"
    "markdown" -> "Markdown"
    "txt" -> "Text"
    else -> format.uppercase(Locale.ROOT)
}

fun formatBadge(format: String): String =
    if (format == "markdown") "MD" else format.uppercase(Locale.ROOT)

fun formatBytes(bytes: ULong): String {
    if (bytes < 1024uL) return "$bytes B"
    val units = arrayOf("KB", "MB", "GB", "TB")
    var value = bytes.toDouble()
    var unit = -1
    do {
        value /= 1024.0
        unit++
    } while (value >= 1024.0 && unit < units.lastIndex)
    val text = if (value >= 10.0) {
        String.format(Locale.US, "%.0f", value)
    } else {
        String.format(Locale.US, "%.1f", value)
    }
    return "$text ${units[unit]}"
}
