package com.umbra3l.spectacles.nativeapp

import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONObject

// Locator formats are shared with the web app (src/lib/reader.ts) so progress
// synced from either side restores on the other.

internal fun clamp01(value: Double): Double = if (value.isFinite()) value.coerceIn(0.0, 1.0) else 0.0

/** Scroll ratio from 0 to 1, rounded to 4 decimals like the web's `Number(ratio.toFixed(4))`. */
internal fun scrollLocator(ratio: Double): String {
    val rounded = String.format(Locale.US, "%.4f", clamp01(ratio)).trimEnd('0').trimEnd('.')
    return """{"kind":"scroll","ratio":$rounded}"""
}

/** 1-based page plus total, clamped to the document. */
internal fun pageLocator(page: Int, total: Int): String {
    val totalPages = total.coerceAtLeast(1)
    val clamped = page.coerceIn(1, totalPages)
    return """{"kind":"page","page":$clamped,"total":$totalPages}"""
}

internal fun scrollRatio(scroll: Int, maxScroll: Int): Double =
    if (maxScroll <= 0) 0.0 else (scroll.toDouble() / maxScroll).coerceIn(0.0, 1.0)

/** Restores the scroll ratio from the stored locator, falling back to the stored percent. */
internal fun parseScrollRatio(locator: String?, percent: Double): Double {
    val json = locator?.let { runCatching { JSONObject(it) }.getOrNull() }
    if (json != null && json.optString("kind") == "scroll") {
        val ratio = json.optDouble("ratio", Double.NaN)
        if (ratio.isFinite()) return clamp01(ratio)
    }
    return clamp01(percent)
}

/** Restores the 1-based page from the stored locator, falling back to the stored percent. */
internal fun parsePdfPage(locator: String?, percent: Double, totalPages: Int): Int {
    val total = totalPages.coerceAtLeast(1)
    val json = locator?.let { runCatching { JSONObject(it) }.getOrNull() }
    if (json != null && json.optString("kind") == "page") {
        val page = json.optDouble("page", Double.NaN)
        if (page.isFinite()) return page.roundToInt().coerceIn(1, total)
    }
    return (clamp01(percent) * total).roundToInt().coerceIn(1, total)
}

/**
 * Writes reading progress off the main thread. Updates are conflated to the newest
 * position, and a position whose locator matches what was last written is skipped so
 * simply opening a book never bumps its sync timestamp.
 */
internal class ProgressWriter(
    private val core: CoreHolder,
    private val hash: String,
    initialLocator: String,
) {
    private data class Position(val locator: String, val percent: Double)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val updates = Channel<Position>(Channel.CONFLATED)
    private var lastWritten: String? = initialLocator

    private val worker = scope.launch {
        for (position in updates) {
            if (position.locator == lastWritten) continue
            try {
                core.get().saveProgress(hash, position.locator, position.percent)
                lastWritten = position.locator
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Progress is best-effort; the next scroll retries.
            }
        }
    }

    fun submit(locator: String, percent: Double) {
        updates.trySend(Position(locator, percent))
    }

    /**
     * Queues the final position, closes the queue and waits for the worker to drain.
     * Waiting matters: the library reloads right after the reader leaves and should
     * read the progress this session just wrote.
     */
    fun close(locator: String, percent: Double) {
        updates.trySend(Position(locator, percent))
        updates.close()
        runBlocking { worker.join() }
    }
}
