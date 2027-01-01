package com.umbra3l.spectacles.nativeapp

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.ConsoleMessage
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import java.io.ByteArrayInputStream
import java.io.InputStream
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.json.JSONObject

// The bundled foliate-js reader in native/reader-web talks to this screen over
// a local-only origin; see native/reader-web/main.ts for the JS bridge contract.
private const val EpubHost = "spectacles.local"
private const val EpubReaderUrl = "https://spectacles.local/reader/index.html"
private const val EpubBookUrl = "https://spectacles.local/book.epub"
private const val EpubTag = "SpectaclesEpub"
private const val EpubStartTimeoutMs = 10_000L
private const val EpubOpenTimeoutMs = 20_000L

private sealed interface EpubPhase {
    data object Loading : EpubPhase
    data object Ready : EpubPhase
    data class Failed(val message: String) : EpubPhase
}

private data class EpubStart(val locator: String?, val percent: Double)

/**
 * EPUB reader. foliate-js runs in a WebView served from the APK's generated
 * assets, and progress is saved in the same CFI locator shape as the web app
 * so positions sync both ways.
 */
@Composable
fun EpubReaderScreen(book: Book, core: CoreHolder, onBack: () -> Unit) {
    val colors = Stillwater.colors
    val theme = if (colors.isDark) "dark" else "light"
    var reloadKey by remember { mutableIntStateOf(0) }
    var start by remember(book.hash, reloadKey) { mutableStateOf<EpubStart?>(null) }

    LaunchedEffect(book.hash, reloadKey) {
        start = withContext(Dispatchers.IO) {
            val entry = try {
                core.get().listProgress().firstOrNull { it.hash == book.hash }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                null
            }
            EpubStart(entry?.locator, clamp01(entry?.percent ?: 0.0))
        }
    }

    val current = start
    if (current == null) {
        BackHandler(onBack = onBack)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(colors.canvas),
        ) {
            ReaderTopBar(title = bookTitle(book), subtitle = formatName(book.format), onBack = onBack)
            ReaderLoading()
        }
        return
    }

    key(book.hash, reloadKey) {
        EpubReaderSession(
            book = book,
            core = core,
            start = current,
            theme = theme,
            onRetry = { reloadKey++ },
            onBack = onBack,
        )
    }
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun EpubReaderSession(
    book: Book,
    core: CoreHolder,
    start: EpubStart,
    theme: String,
    onRetry: () -> Unit,
    onBack: () -> Unit,
) {
    val colors = Stillwater.colors
    val context = LocalContext.current
    val title = bookTitle(book)
    var phase by remember { mutableStateOf<EpubPhase>(EpubPhase.Loading) }

    val restored = remember { parseCfiLocator(start.locator, start.percent) }
    val writer = remember {
        EpubProgressWriter(core, book.hash, cfiLocator(restored.first ?: "", restored.second))
    }
    val configJson = remember(theme) {
        JSONObject()
            .put("bookUrl", EpubBookUrl)
            .put("locator", start.locator ?: JSONObject.NULL)
            .put("percent", start.percent)
            .put("theme", theme)
            .toString()
    }
    val mainHandler = remember { Handler(Looper.getMainLooper()) }
    val released = remember { AtomicBoolean(false) }
    val opened = remember { AtomicBoolean(false) }
    val relocated = remember { AtomicBoolean(false) }
    val lastStage = remember { AtomicReference("") }
    val lastConsole = remember { AtomicReference("") }
    val lastDebug = remember { AtomicReference("") }

    // Appended to timeout/script failures so a screenshot tells us where it stopped.
    val diagnostics: () -> String = {
        val parts = listOfNotNull(
            lastStage.get().takeIf { it.isNotBlank() }?.let { "stage: $it" },
            lastDebug.get().takeIf { it.isNotBlank() }?.let { "debug: $it" },
            lastConsole.get().takeIf { it.isNotBlank() }?.let { "console: $it" },
        )
        if (parts.isEmpty()) "" else " (" + parts.joinToString("; ").take(240) + ")"
    }

    // Bridge callbacks arrive on WebView's bridge thread; state changes hop to main.
    val fail: (String) -> Unit = { message ->
        mainHandler.post {
            if (!released.get() && phase !is EpubPhase.Failed) {
                Log.w(EpubTag, "failed: $message")
                phase = EpubPhase.Failed(message)
            }
        }
    }

    val startTimeout = remember {
        Runnable {
            if (!released.get() && !opened.get() && phase !is EpubPhase.Failed) {
                fail("The reader didn't start on this device.${diagnostics()}")
            }
        }
    }
    val openTimeout = remember {
        Runnable {
            if (!released.get() && !relocated.get() && phase is EpubPhase.Ready) {
                fail("This EPUB took too long to open.${diagnostics()}")
            }
        }
    }

    val webView = remember {
        WebView(context).apply {
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            // A paged reader wants the CSS viewport to match the WebView exactly.
            settings.setSupportZoom(false)
            settings.builtInZoomControls = false
            settings.displayZoomControls = false
            settings.useWideViewPort = false
            settings.loadWithOverviewMode = false
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                // The reader picks its own light/dark styles; don't let WebView recolor them.
                settings.setAlgorithmicDarkeningAllowed(false)
            }
            setBackgroundColor(colors.canvas.toArgb())
        }
    }

    val bridge = remember {
        EpubBridge(
            ready = {
                mainHandler.post {
                    if (released.get() || phase is EpubPhase.Failed || !opened.compareAndSet(false, true)) {
                        return@post
                    }
                    phase = EpubPhase.Ready
                    val openCall = "window.SpectaclesReader.open(" + JSONObject.quote(configJson) + ")"
                    val call = "(function(){try{" +
                        "if(window.SpectaclesReader&&typeof window.SpectaclesReader.open==='function'){" +
                        openCall + ";return 'ok';}" +
                        "return 'missing';}catch(e){return 'error:'+(e&&e.message||e);}})()"
                    webView.evaluateJavascript(call) { result ->
                        if (released.get() || phase is EpubPhase.Failed) return@evaluateJavascript
                        if (result != "\"ok\"") {
                            Log.w(EpubTag, "open() not invoked: $result")
                            fail("The reader script didn't load.${diagnostics()}")
                            return@evaluateJavascript
                        }
                        mainHandler.postDelayed(openTimeout, EpubOpenTimeoutMs)
                    }
                }
            },
            relocate = { cfi, fraction ->
                relocated.set(true)
                writer.submit(cfiLocator(cfi, clamp01(fraction)), clamp01(fraction))
            },
            error = { message -> fail(message) },
            stage = { stage ->
                if (!stage.isNullOrBlank()) {
                    lastStage.set(stage)
                    Log.d(EpubTag, "stage: $stage")
                }
            },
            debug = { json ->
                if (!json.isNullOrBlank()) {
                    lastDebug.set(json)
                    Log.i(EpubTag, "debug: $json")
                }
            },
        )
    }

    val handleBack = {
        webView.stopLoading()
        writer.close()
        onBack()
    }
    BackHandler(onBack = handleBack)

    DisposableEffect(webView) {
        webView.webChromeClient = object : WebChromeClient() {
            override fun onConsoleMessage(message: ConsoleMessage?): Boolean {
                val text = message?.message() ?: return true
                val where = "${message.sourceId()}:${message.lineNumber()}"
                when (message.messageLevel()) {
                    ConsoleMessage.MessageLevel.ERROR -> {
                        lastConsole.set(text)
                        Log.e(EpubTag, "console: $text ($where)")
                    }
                    ConsoleMessage.MessageLevel.WARNING -> Log.w(EpubTag, "console: $text ($where)")
                    else -> Log.d(EpubTag, "console: $text ($where)")
                }
                return true
            }
        }
        webView.addJavascriptInterface(bridge, "SpectaclesHost")
        webView.webViewClient = EpubViewClient(context, core, book.hash, onError = fail)
        webView.loadUrl(EpubReaderUrl)
        mainHandler.postDelayed(startTimeout, EpubStartTimeoutMs)
        onDispose {
            released.set(true)
            mainHandler.removeCallbacks(startTimeout)
            mainHandler.removeCallbacks(openTimeout)
            writer.close()
            webView.removeJavascriptInterface("SpectaclesHost")
            webView.stopLoading()
            webView.destroy()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        ReaderTopBar(title = title, subtitle = formatName(book.format), onBack = handleBack)
        Box(modifier = Modifier.fillMaxSize()) {
            AndroidView(factory = { webView }, modifier = Modifier.fillMaxSize())
            when (val current = phase) {
                EpubPhase.Loading -> ReaderLoading()
                EpubPhase.Ready -> Unit
                is EpubPhase.Failed -> Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(colors.canvas),
                ) {
                    ReaderError(
                        title = "Couldn't open this EPUB",
                        message = current.message,
                        onRetry = onRetry,
                    )
                }
            }
        }
    }
}

/**
 * Methods exposed to the bundled JS as `window.SpectaclesHost`. Non-private so
 * the WebView Java bridge can always reach the annotated public methods.
 */
internal class EpubBridge(
    private val ready: () -> Unit,
    private val relocate: (String, Double) -> Unit,
    private val error: (String) -> Unit,
    private val stage: (String?) -> Unit,
    private val debug: (String?) -> Unit,
) {
    @JavascriptInterface
    fun onReady() = ready()

    @JavascriptInterface
    fun onRelocate(cfi: String?, fraction: Double) = relocate(cfi ?: "", fraction)

    @JavascriptInterface
    fun onError(message: String?) = error(message?.takeIf { it.isNotBlank() } ?: "Couldn't open this EPUB.")

    @JavascriptInterface
    fun onStage(stage: String?) = stage(stage)

    @JavascriptInterface
    fun onDebug(json: String?) = debug(json)
}

/**
 * Serves the generated reader assets and the book's EPUB bytes from
 * https://spectacles.local so the WebView never touches the network.
 */
private class EpubViewClient(
    private val context: Context,
    private val core: CoreHolder,
    private val hash: String,
    private val onError: (String) -> Unit,
) : WebViewClient() {
    @Volatile
    private var bookBytes: ByteArray? = null

    override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse? {
        val url = request?.url ?: return null
        if (url.scheme != "https" || url.host != EpubHost) return null
        val path = url.path ?: return null
        return try {
            when {
                path == "/book.epub" -> bookResponse()
                path == "/reader" || path == "/reader/" -> asset("reader/index.html")
                path.startsWith("/reader/") && !path.contains("..") -> asset(path.removePrefix("/"))
                path == "/favicon.ico" -> response("image/x-icon", null, 204, "No Content", ByteArrayInputStream(ByteArray(0)))
                else -> notFound()
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.e(EpubTag, "serving $path failed", e)
            response("text/plain", "utf-8", 500, "Error", ByteArrayInputStream(ByteArray(0)))
        }
    }

    private fun bookResponse(): WebResourceResponse {
        val bytes = try {
            bookBytes ?: core.get().readBookBytes(hash).also { bookBytes = it }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.e(EpubTag, "reading EPUB bytes failed", e)
            val message = "Couldn't read this book from this device: ${e.message ?: e.javaClass.simpleName}"
            return response("text/plain", "utf-8", 500, "Error", ByteArrayInputStream(message.toByteArray()))
        }
        return response("application/epub+zip", null, 200, "OK", ByteArrayInputStream(bytes))
    }

    override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
        val url = request?.url ?: return true
        // Only real web navigation is blocked; blob:/about:/data: belong to foliate's iframe.
        if (url.scheme != "http" && url.scheme != "https") return false
        val external = !(url.scheme == "https" && url.host == EpubHost)
        if (external) Log.d(EpubTag, "blocked navigation: $url")
        return external
    }

    override fun onReceivedError(view: WebView?, request: WebResourceRequest?, error: WebResourceError?) {
        if (request?.isForMainFrame != true) return
        val reason = error?.description?.toString()?.takeIf { it.isNotBlank() }
        Log.e(EpubTag, "main frame error ${error?.errorCode}: $reason")
        onError("The reader couldn't be loaded on this device" + (reason?.let { " ($it)" } ?: "") + ".")
    }

    override fun onReceivedHttpError(
        view: WebView?,
        request: WebResourceRequest?,
        errorResponse: WebResourceResponse?,
    ) {
        if (request?.isForMainFrame != true) return
        val status = errorResponse?.statusCode
        Log.e(EpubTag, "main frame HTTP error: $status")
        onError("The reader couldn't be loaded on this device" + (status?.let { " (HTTP $it)" } ?: "") + ".")
    }

    override fun onRenderProcessGone(view: WebView?, detail: RenderProcessGoneDetail?): Boolean {
        onError("The reader stopped unexpectedly on this device.")
        return true
    }

    private fun asset(path: String): WebResourceResponse {
        val extension = path.substringAfterLast('.', "").lowercase(Locale.US)
        val mime = EpubMimeTypes[extension] ?: return notFound()
        val stream = try {
            context.assets.open(path)
        } catch (_: Exception) {
            Log.w(EpubTag, "missing asset: $path")
            return notFound()
        }
        val encoding = if (isTextMime(mime)) "utf-8" else null
        return response(mime, encoding, 200, "OK", stream)
    }

    private fun notFound(): WebResourceResponse =
        response("text/plain", "utf-8", 404, "Not Found", ByteArrayInputStream(ByteArray(0)))

    private fun response(
        mime: String,
        encoding: String?,
        status: Int,
        reason: String,
        stream: InputStream,
    ): WebResourceResponse = WebResourceResponse(
        mime,
        encoding,
        status,
        reason,
        mapOf("Cache-Control" to "no-cache", "Access-Control-Allow-Origin" to "*"),
        stream,
    )
}

private val EpubMimeTypes = mapOf(
    "html" to "text/html",
    "js" to "text/javascript",
    "mjs" to "text/javascript",
    "css" to "text/css",
    "json" to "application/json",
    "wasm" to "application/wasm",
    "svg" to "image/svg+xml",
    "png" to "image/png",
    "jpg" to "image/jpeg",
    "jpeg" to "image/jpeg",
    "gif" to "image/gif",
    "webp" to "image/webp",
    "woff" to "font/woff",
    "woff2" to "font/woff2",
    "ttf" to "font/ttf",
    "otf" to "font/otf",
)

private fun isTextMime(mime: String): Boolean =
    mime.startsWith("text/") || mime == "application/json" || mime == "image/svg+xml"

/**
 * EPUB progress writer: waits for page turns to settle for 600ms, conflates
 * updates to the newest position, and skips a write when the locator matches
 * what was last written (so opening a book never bumps its sync timestamp).
 */
private class EpubProgressWriter(
    private val core: CoreHolder,
    private val hash: String,
    initialLocator: String,
) {
    private data class Position(val locator: String, val percent: Double)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val updates = Channel<Position>(Channel.CONFLATED)

    @Volatile
    private var lastWritten: String? = initialLocator

    @Volatile
    private var latest: Position? = null

    @Volatile
    private var closing = false

    private val worker = scope.launch {
        for (first in updates) {
            var position = first
            while (!closing) {
                delay(600)
                val next = updates.tryReceive().getOrNull() ?: break
                position = next
            }
            // Closing: drain to the newest position and save it right away.
            while (closing) {
                val next = updates.tryReceive().getOrNull() ?: break
                position = next
            }
            if (position.locator == lastWritten) continue
            try {
                core.get().saveProgress(hash, position.locator, position.percent)
                lastWritten = position.locator
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Progress is best-effort; the next page turn retries.
            }
        }
    }

    fun submit(locator: String, percent: Double) {
        val position = Position(locator, percent)
        latest = position
        updates.trySend(position)
    }

    /** Saves the newest position and waits for the writer to drain. */
    fun close() {
        closing = true
        latest?.let { updates.trySend(it) }
        updates.close()
        runBlocking { worker.join() }
    }
}

/** Restores the CFI and fraction from the stored locator, falling back to the stored percent. */
internal fun parseCfiLocator(locator: String?, percent: Double): Pair<String?, Double> {
    val fallback = clamp01(percent)
    val json = locator?.let { runCatching { JSONObject(it) }.getOrNull() }
    if (json != null && json.optString("kind") == "cfi") {
        val cfi = json.optString("cfi").takeIf { it.isNotEmpty() }
        val fraction = json.optDouble("fraction", Double.NaN)
        return cfi to if (fraction.isFinite()) clamp01(fraction) else fallback
    }
    return null to fallback
}

/** Web-compatible EPUB locator: `{"kind":"cfi","cfi":"...","fraction":0.4235}`, 4-decimal fraction. */
internal fun cfiLocator(cfi: String, fraction: Double): String {
    val rounded = String.format(Locale.US, "%.4f", clamp01(fraction)).trimEnd('0').trimEnd('.')
    return """{"kind":"cfi","cfi":${JSONObject.quote(cfi)},"fraction":$rounded}"""
}
