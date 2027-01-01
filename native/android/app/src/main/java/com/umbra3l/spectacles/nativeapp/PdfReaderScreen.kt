package com.umbra3l.spectacles.nativeapp

import android.graphics.Bitmap
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

private sealed interface PdfReaderState {
    data object Loading : PdfReaderState
    data class Failed(val message: String) : PdfReaderState
    data class Ready(val document: PdfBook, val initialPage: Int) : PdfReaderState
}

@Composable
fun PdfReaderScreen(book: Book, core: CoreHolder, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    val title = bookTitle(book)
    var reloadKey by remember { mutableIntStateOf(0) }
    var state by remember { mutableStateOf<PdfReaderState>(PdfReaderState.Loading) }

    LaunchedEffect(book.hash, reloadKey) {
        state = PdfReaderState.Loading
        var opened: PdfBook? = null
        state = try {
            withContext(Dispatchers.IO) {
                val document = PdfBook.open(File(book.path))
                opened = document
                try {
                    if (document.pageCount <= 0) throw IOException("empty document")
                    val entry = try {
                        core.get().listProgress().firstOrNull { it.hash == book.hash }
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        null
                    }
                    val page = parsePdfPage(entry?.locator, entry?.percent ?: 0.0, document.pageCount)
                    PdfReaderState.Ready(document, page)
                } catch (e: Exception) {
                    opened = null
                    document.dispose()
                    throw e
                }
            }
        } catch (e: CancellationException) {
            // The reader left while the document was opening; release it.
            opened?.dispose()
            throw e
        } catch (e: Exception) {
            PdfReaderState.Failed(pdfErrorMessage(e))
        }
    }

    DisposableEffect(state) {
        val current = state as? PdfReaderState.Ready
        onDispose { current?.document?.dispose() }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        when (val current = state) {
            PdfReaderState.Loading -> {
                ReaderTopBar(title = title, subtitle = formatName(book.format), onBack = onBack)
                ReaderLoading()
            }
            is PdfReaderState.Failed -> {
                ReaderTopBar(title = title, subtitle = formatName(book.format), onBack = onBack)
                ReaderError(
                    title = "Couldn't open this PDF",
                    message = current.message,
                    onRetry = { reloadKey++ },
                )
            }
            is PdfReaderState.Ready -> PdfReaderContent(
                book = book,
                core = core,
                document = current.document,
                initialPage = current.initialPage,
                title = title,
                onBack = onBack,
            )
        }
    }
}

@Composable
private fun PdfReaderContent(
    book: Book,
    core: CoreHolder,
    document: PdfBook,
    initialPage: Int,
    title: String,
    onBack: () -> Unit,
) {
    val colors = Stillwater.colors
    val total = document.pageCount
    val pagerState = rememberPagerState(
        initialPage = (initialPage - 1).coerceIn(0, total - 1),
        pageCount = { total },
    )
    val writer = remember(document) { ProgressWriter(core, book.hash, pageLocator(initialPage, total)) }

    // Save ~400ms after the current page settles; the restored page itself is not saved.
    LaunchedEffect(pagerState) {
        snapshotFlow { pagerState.currentPage }
            .drop(1)
            .collectLatest { index ->
                delay(400)
                val page = index + 1
                writer.submit(pageLocator(page, total), page.toDouble() / total)
            }
    }

    DisposableEffect(pagerState) {
        onDispose {
            val page = pagerState.currentPage + 1
            writer.close(pageLocator(page, total), page.toDouble() / total)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        ReaderTopBar(
            title = title,
            subtitle = formatName(book.format),
            trailing = "${pagerState.currentPage + 1} / $total",
            onBack = onBack,
        )
        HorizontalPager(
            state = pagerState,
            modifier = Modifier.fillMaxSize(),
        ) { index ->
            PdfPage(document = document, index = index)
        }
    }
}

@Composable
private fun PdfPage(document: PdfBook, index: Int) {
    val colors = Stillwater.colors
    val density = LocalDensity.current
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val width = with(density) { (maxWidth - PageMargin * 2).roundToPx().coerceIn(480, 1620) }
        var image by remember(index, width) { mutableStateOf(document.cached(index)) }
        var failed by remember(index, width) { mutableStateOf(false) }

        LaunchedEffect(index, width) {
            if (image == null) {
                try {
                    image = document.render(index, width)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    failed = true
                }
            }
        }

        val bitmap = image
        when {
            bitmap != null -> Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Image(
                    bitmap = bitmap,
                    contentDescription = "Page ${index + 1}",
                    contentScale = ContentScale.FillWidth,
                    modifier = Modifier
                        .padding(horizontal = PageMargin, vertical = 8.dp)
                        .fillMaxWidth()
                        .aspectRatio(bitmap.width.toFloat() / bitmap.height.toFloat())
                        .clip(PageShape)
                        .border(1.dp, colors.lineStrong, PageShape),
                )
            }
            failed -> Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    text = "Couldn't render this page.",
                    style = StillwaterType.body,
                    color = colors.ink2,
                )
            }
            else -> Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(
                    color = colors.accent,
                    strokeWidth = 3.dp,
                    modifier = Modifier.size(28.dp),
                )
            }
        }
    }
}

private val PageMargin = 10.dp
private val PageShape = RoundedCornerShape(4.dp)

private fun pdfErrorMessage(e: Exception): String = when (e) {
    is FileNotFoundException -> "This PDF file is missing from this device."
    is SecurityException -> "This PDF is password-protected, which the native reader can't open yet."
    is IOException -> "This PDF appears to be damaged and couldn't be opened."
    else -> e.message?.takeIf { it.isNotBlank() } ?: "Couldn't open this PDF."
}

/**
 * Owns one [PdfRenderer] plus a 3-page bitmap cache. PdfRenderer is not
 * thread-safe, so every open/render/close call runs under [mutex] on IO.
 * Evicted bitmaps are left for the GC instead of being recycled, which avoids
 * recycling one that is still being drawn.
 */
private class PdfBook private constructor(
    private val renderer: PdfRenderer,
    private val pfd: ParcelFileDescriptor,
) {
    val pageCount: Int = renderer.pageCount
    private val mutex = Mutex()
    private val cache = object : LinkedHashMap<Int, Bitmap>(4, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, Bitmap>?): Boolean =
            size > CACHE_PAGES
    }

    fun cached(index: Int): ImageBitmap? =
        synchronized(cache) { cache[index] }?.asImageBitmap()

    suspend fun render(index: Int, width: Int): ImageBitmap = withContext(Dispatchers.IO) {
        mutex.withLock {
            synchronized(cache) { cache[index] }?.let { return@withLock it.asImageBitmap() }
            val page = renderer.openPage(index)
            try {
                val ratio = page.height.toDouble() / page.width.coerceAtLeast(1)
                var widthPx = width
                var heightPx = (widthPx * ratio).roundToInt().coerceAtLeast(1)
                if (heightPx > MAX_PAGE_SIDE) {
                    heightPx = MAX_PAGE_SIDE
                    widthPx = (heightPx / ratio).roundToInt().coerceAtLeast(1)
                }
                val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
                bitmap.eraseColor(android.graphics.Color.WHITE)
                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                synchronized(cache) { cache[index] = bitmap }
                bitmap.asImageBitmap()
            } finally {
                page.close()
            }
        }
    }

    /** Closes the renderer and descriptor off the main thread; safe to call from onDispose. */
    fun dispose() {
        CoroutineScope(Dispatchers.IO).launch {
            mutex.withLock {
                runCatching { renderer.close() }
                runCatching { pfd.close() }
                synchronized(cache) { cache.clear() }
            }
        }
    }

    companion object {
        private const val CACHE_PAGES = 3
        private const val MAX_PAGE_SIDE = 4096

        fun open(file: File): PdfBook {
            val pfd = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
            val renderer = try {
                PdfRenderer(pfd)
            } catch (e: Exception) {
                runCatching { pfd.close() }
                throw e
            }
            return PdfBook(renderer, pfd)
        }
    }
}
