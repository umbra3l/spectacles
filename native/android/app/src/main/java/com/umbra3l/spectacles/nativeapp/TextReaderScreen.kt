package com.umbra3l.spectacles.nativeapp

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.nativeapp.ui.theme.Manrope
import com.umbra3l.spectacles.nativeapp.ui.theme.SourceSerif
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

private sealed interface TextReaderState {
    data object Loading : TextReaderState
    data class Failed(val message: String) : TextReaderState
    data class Ready(
        val blocks: List<MdBlock>,
        val paragraphs: List<String>,
        val initialRatio: Double,
    ) : TextReaderState
}

/**
 * Markdown / plain-text reader. The whole document renders in one scrolling
 * column so the scroll ratio is the same fraction the web reader stores and
 * restores pixel-accurately on this device.
 */
@Composable
fun TextReaderScreen(book: Book, core: CoreHolder, markdown: Boolean, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    var reloadKey by remember { mutableIntStateOf(0) }
    var state by remember { mutableStateOf<TextReaderState>(TextReaderState.Loading) }

    LaunchedEffect(book.hash, markdown, reloadKey) {
        state = TextReaderState.Loading
        state = try {
            withContext(Dispatchers.IO) {
                val handle = core.get()
                val text = handle.readText(book.hash)
                val entry = try {
                    handle.listProgress().firstOrNull { it.hash == book.hash }
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    null
                }
                val ratio = parseScrollRatio(entry?.locator, entry?.percent ?: 0.0)
                if (markdown) {
                    TextReaderState.Ready(parseMarkdownBlocks(text), emptyList(), ratio)
                } else {
                    TextReaderState.Ready(emptyList(), parsePlainParagraphs(text), ratio)
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            TextReaderState.Failed(e.message?.takeIf { it.isNotBlank() } ?: "Couldn't read this book.")
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        ReaderTopBar(
            title = bookTitle(book),
            subtitle = formatName(book.format),
            onBack = onBack,
        )
        when (val current = state) {
            TextReaderState.Loading -> ReaderLoading()
            is TextReaderState.Failed -> ReaderError(
                title = "Couldn't open this book",
                message = current.message,
                onRetry = { reloadKey++ },
            )
            is TextReaderState.Ready -> TextReaderBody(
                content = current,
                markdown = markdown,
                hash = book.hash,
                core = core,
            )
        }
    }
}

@Composable
private fun TextReaderBody(content: TextReaderState.Ready, markdown: Boolean, hash: String, core: CoreHolder) {
    val colors = Stillwater.colors
    val empty = if (markdown) content.blocks.isEmpty() else content.paragraphs.isEmpty()
    if (empty) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 32.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = "This document is empty.",
                style = StillwaterType.body,
                color = colors.ink2,
                textAlign = TextAlign.Center,
            )
        }
        return
    }

    val scrollState = rememberScrollState()
    val writer = remember(hash) { ProgressWriter(core, hash, scrollLocator(content.initialRatio)) }
    var restored by remember { mutableStateOf(content.initialRatio <= 0.0) }

    // Restore once the column has a real scroll range.
    LaunchedEffect(Unit) {
        if (!restored) {
            val max = withTimeoutOrNull(3000) {
                snapshotFlow { scrollState.maxValue }.first { it > 0 }
            }
            if (max != null) {
                scrollState.scrollTo((content.initialRatio * max).roundToInt().coerceIn(0, max))
            }
            restored = true
        }
    }

    // Save ~600ms after scrolling pauses; the restored position itself is not saved.
    LaunchedEffect(writer, restored) {
        if (!restored) return@LaunchedEffect
        snapshotFlow { scrollRatio(scrollState.value, scrollState.maxValue) }
            .drop(1)
            .collectLatest { ratio ->
                delay(600)
                writer.submit(scrollLocator(ratio), ratio)
            }
    }

    DisposableEffect(writer) {
        onDispose {
            val ratio = scrollRatio(scrollState.value, scrollState.maxValue)
            writer.close(scrollLocator(ratio), ratio)
        }
    }

    SelectionContainer(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scrollState)
                .padding(horizontal = 22.dp),
        ) {
            Spacer(Modifier.height(18.dp))
            if (markdown) {
                MarkdownBlocks(content.blocks)
            } else {
                content.paragraphs.forEach { paragraph ->
                    Text(
                        text = paragraph,
                        style = ReaderBody,
                        color = colors.ink,
                        modifier = Modifier.padding(vertical = 6.dp),
                    )
                }
            }
            Spacer(Modifier.height(56.dp))
        }
    }
}

@Composable
private fun MarkdownBlocks(blocks: List<MdBlock>) {
    val colors = Stillwater.colors
    val codeStyle = SpanStyle(fontFamily = FontFamily.Monospace, background = colors.sunken)
    blocks.forEach { block ->
        when (block) {
            is MdBlock.Heading -> Text(
                text = parseInline(block.text, codeStyle),
                style = headingStyle(block.level),
                color = colors.ink,
                modifier = Modifier.padding(top = if (block.level <= 2) 16.dp else 10.dp, bottom = 2.dp),
            )
            is MdBlock.Paragraph -> Text(
                text = parseInline(block.text, codeStyle),
                style = ReaderBody,
                color = colors.ink,
                modifier = Modifier.padding(vertical = 6.dp),
            )
            is MdBlock.ListItem -> Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 4.dp + (block.depth * 18).dp, top = 2.dp, bottom = 2.dp),
            ) {
                Text(
                    text = block.marker,
                    style = ReaderBody,
                    color = colors.ink2,
                    modifier = Modifier.width(if (block.marker == "•") 16.dp else 30.dp),
                )
                Text(
                    text = parseInline(block.text, codeStyle),
                    style = ReaderBody,
                    color = colors.ink,
                    modifier = Modifier.weight(1f),
                )
            }
            is MdBlock.Quote -> Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 6.dp)
                    .height(IntrinsicSize.Min),
            ) {
                Box(
                    modifier = Modifier
                        .width(3.dp)
                        .fillMaxHeight()
                        .clip(RoundedCornerShape(2.dp))
                        .background(colors.lineStrong),
                )
                Spacer(Modifier.width(12.dp))
                Text(
                    text = parseInline(block.text, codeStyle),
                    style = ReaderBody.copy(fontStyle = FontStyle.Italic),
                    color = colors.ink2,
                    modifier = Modifier.weight(1f),
                )
            }
            is MdBlock.Code -> Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 8.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(colors.sunken)
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 14.dp, vertical = 12.dp),
            ) {
                Text(
                    text = block.code,
                    style = ReaderCode,
                    color = colors.ink,
                    softWrap = false,
                )
            }
            MdBlock.Rule -> Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 14.dp)
                    .height(1.dp)
                    .background(colors.lineStrong),
            )
        }
    }
}

private val ReaderBody = TextStyle(
    fontFamily = SourceSerif,
    fontWeight = FontWeight.Normal,
    fontSize = 17.5.sp,
    lineHeight = 30.sp,
)

private val ReaderCode = TextStyle(
    fontFamily = FontFamily.Monospace,
    fontWeight = FontWeight.Normal,
    fontSize = 13.5.sp,
    lineHeight = 20.sp,
)

private fun headingStyle(level: Int): TextStyle = when (level) {
    1 -> TextStyle(fontFamily = SourceSerif, fontWeight = FontWeight.Bold, fontSize = 28.sp, lineHeight = 35.sp)
    2 -> TextStyle(fontFamily = SourceSerif, fontWeight = FontWeight.Bold, fontSize = 23.sp, lineHeight = 30.sp)
    3 -> TextStyle(fontFamily = SourceSerif, fontWeight = FontWeight.Bold, fontSize = 20.sp, lineHeight = 27.sp)
    4 -> TextStyle(fontFamily = Manrope, fontWeight = FontWeight.Bold, fontSize = 17.sp, lineHeight = 24.sp)
    5 -> TextStyle(fontFamily = Manrope, fontWeight = FontWeight.Bold, fontSize = 15.sp, lineHeight = 22.sp)
    else -> TextStyle(fontFamily = Manrope, fontWeight = FontWeight.SemiBold, fontSize = 14.sp, lineHeight = 20.sp)
}
