package com.umbra3l.spectacles.nativeapp

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.nativeapp.ui.theme.SourceSerif
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

/** Routes a downloaded book to the reader for its format. */
@Composable
fun ReaderScreen(book: Book, core: CoreHolder, onBack: () -> Unit) {
    when (book.format) {
        "pdf" -> PdfReaderScreen(book = book, core = core, onBack = onBack)
        "markdown" -> TextReaderScreen(book = book, core = core, markdown = true, onBack = onBack)
        "txt" -> TextReaderScreen(book = book, core = core, markdown = false, onBack = onBack)
        else -> ComingSoonReaderScreen(book = book, onBack = onBack)
    }
}

/** EPUB (and unknown formats) wait for the next native pass. */
@Composable
private fun ComingSoonReaderScreen(book: Book, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    val title = bookTitle(book)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        ReaderTopBar(title = title, subtitle = formatName(book.format), onBack = onBack)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 32.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Box(
                modifier = Modifier
                    .size(width = 64.dp, height = 84.dp)
                    .background(colors.accentSoft, RoundedCornerShape(10.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = formatBadge(book.format),
                    style = StillwaterType.coverFormat,
                    color = colors.accent,
                )
            }
            Spacer(Modifier.height(20.dp))
            Text(
                text = title,
                style = StillwaterType.section,
                color = colors.ink,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = "${formatName(book.format)} · ${formatBytes(book.size)}",
                style = StillwaterType.meta,
                color = colors.ink2,
            )
            Spacer(Modifier.height(16.dp))
            Text(
                text = if (book.format == "epub") {
                    "EPUB reading is coming in the next native pass."
                } else {
                    "This format isn't supported in the native reader yet."
                },
                style = StillwaterType.body,
                color = colors.ink2,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 280.dp),
            )
        }
    }
}

/** Shared reader chrome: back arrow, truncated title, format label, optional trailing counter. */
@Composable
internal fun ReaderTopBar(
    title: String,
    onBack: () -> Unit,
    subtitle: String? = null,
    trailing: String? = null,
) {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.canvas),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 10.dp, end = 20.dp, top = 10.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BackButton(onBack)
            Spacer(Modifier.width(8.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = ReaderTopTitle,
                    color = colors.ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (subtitle != null) {
                    Text(
                        text = subtitle,
                        style = StillwaterType.meta,
                        color = colors.ink2,
                        maxLines = 1,
                    )
                }
            }
            if (trailing != null) {
                Spacer(Modifier.width(10.dp))
                Text(
                    text = trailing,
                    style = StillwaterType.count,
                    color = colors.ink2,
                    maxLines = 1,
                )
            }
        }
        HorizontalDivider(color = colors.line, thickness = 1.dp)
    }
}

private val ReaderTopTitle = TextStyle(
    fontFamily = SourceSerif,
    fontWeight = FontWeight.SemiBold,
    fontSize = 17.sp,
    lineHeight = 22.sp,
)

@Composable
internal fun ReaderLoading() {
    val colors = Stillwater.colors
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(
            color = colors.accent,
            strokeWidth = 3.dp,
            modifier = Modifier.size(32.dp),
        )
    }
}

@Composable
internal fun ReaderError(title: String, message: String, onRetry: () -> Unit) {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            text = title,
            style = StillwaterType.section,
            color = colors.ink,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = message,
            style = StillwaterType.body,
            color = colors.ink2,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 300.dp),
        )
        Spacer(Modifier.height(20.dp))
        Button(
            onClick = onRetry,
            shape = RoundedCornerShape(999.dp),
            colors = ButtonDefaults.buttonColors(
                containerColor = colors.accent,
                contentColor = colors.onAccent,
            ),
            contentPadding = PaddingValues(horizontal = 22.dp, vertical = 10.dp),
        ) {
            Text(text = "Try again", style = StillwaterType.button)
        }
    }
}
