package com.umbra3l.spectacles.nativeapp

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

/** Placeholder reader screen; the next native pass replaces the body with real rendering. */
@Composable
fun ReaderScreen(book: Book, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    val title = bookTitle(book)
    Column(
        modifier = Modifier
            .fillMaxSize()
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
            Text(
                text = title,
                style = StillwaterType.section,
                color = colors.ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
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
            Spacer(Modifier.height(12.dp))
            Text(
                text = "PDF / EPUB / Markdown reader is coming in the next native pass.",
                style = StillwaterType.body,
                color = colors.ink2,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 280.dp),
            )
        }
    }
}
