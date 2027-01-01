package com.umbra3l.spectacles.nativeapp

import android.content.Context
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.umbra3l.spectacles.core.SpectaclesCore
import com.umbra3l.spectacles.core.SyncInfo
import com.umbra3l.spectacles.core.SyncSummary
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Sync session state backed by the core's persisted sync settings. Every core call
 * hops to [Dispatchers.IO]; failures land in [error] and never block the library.
 */
@Stable
class SyncState(context: Context, private val core: CoreHolder) {
    private val prefs = context.applicationContext
        .getSharedPreferences("native_prefs", Context.MODE_PRIVATE)

    var info by mutableStateOf<SyncInfo?>(null)
        private set
    var statusLoaded by mutableStateOf(false)
        private set
    var busy by mutableStateOf(false) // signing in, registering or signing out
        private set
    var syncing by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
    var message by mutableStateOf<String?>(null)

    /** Last server URL entered on this device. Only the URL is stored, never credentials. */
    var lastServerUrl: String = prefs.getString(KEY_SERVER_URL, "").orEmpty()
        private set

    val configured: Boolean get() = info?.configured == true

    fun initialServerUrl(): String =
        info?.serverUrl?.trim().orEmpty().ifEmpty { lastServerUrl }

    suspend fun refresh() {
        try {
            info = withContext(Dispatchers.IO) { core.get().syncStatus() }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // Keep the previous status; sync is optional.
        }
        statusLoaded = true
    }

    suspend fun signIn(serverUrl: String, username: String, password: String): Boolean =
        authenticate(serverUrl) { core, url -> core.syncLogin(url, username.trim(), password) }

    suspend fun register(serverUrl: String, username: String, password: String): Boolean =
        authenticate(serverUrl) { core, url -> core.syncRegister(url, username.trim(), password) }

    private suspend fun authenticate(
        serverUrl: String,
        call: (SpectaclesCore, String) -> SyncInfo,
    ): Boolean {
        if (busy || syncing) return false
        busy = true
        error = null
        message = null
        return try {
            val url = serverUrl.trim()
            val next = withContext(Dispatchers.IO) { call(core.get(), url) }
            info = next
            rememberServerUrl(next.serverUrl.trim().ifEmpty { url })
            // First sync right after signing in, so the library fills in.
            performSync()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = readableError(e)
            false
        } finally {
            busy = false
        }
    }

    /** Runs a sync when signed in and idle; returns null if skipped or failed. */
    suspend fun syncNow(): SyncSummary? {
        if (busy || syncing || !configured) return null
        return performSync()
    }

    private suspend fun performSync(): SyncSummary? {
        syncing = true
        message = null
        error = null
        return try {
            val (summary, status) = withContext(Dispatchers.IO) {
                val handle = core.get()
                val result = handle.syncNow()
                result to handle.syncStatus()
            }
            info = status
            message = summaryLine(summary)
            summary
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = readableError(e)
            try {
                info = withContext(Dispatchers.IO) { core.get().syncStatus() }
            } catch (e2: CancellationException) {
                throw e2
            } catch (_: Exception) {
                // Keep the last known status.
            }
            null
        } finally {
            syncing = false
        }
    }

    suspend fun signOut() {
        if (busy || syncing) return
        busy = true
        error = null
        message = null
        try {
            info = withContext(Dispatchers.IO) { core.get().syncLogout() }
            message = "Signed out. Your books, progress and notes stay on this device."
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = readableError(e)
        } finally {
            busy = false
        }
    }

    private fun rememberServerUrl(url: String) {
        lastServerUrl = url
        prefs.edit().putString(KEY_SERVER_URL, url).apply()
    }

    private companion object {
        const val KEY_SERVER_URL = "sync_server_url"
    }
}

private fun readableError(e: Exception): String =
    e.message?.trim()?.takeIf { it.isNotEmpty() }
        ?: "Something went wrong. Check your server and connection."

fun summaryLine(summary: SyncSummary): String {
    fun bookPart(count: UInt, verb: String) =
        "$count ${if (count == 1u) "book" else "books"} $verb"

    val parts = buildList {
        if (summary.pushed > 0u) add("${summary.pushed} sent")
        if (summary.pulled > 0u) add("${summary.pulled} received")
        if (summary.booksUploaded > 0u) add(bookPart(summary.booksUploaded, "uploaded"))
        if (summary.booksDownloaded > 0u) add(bookPart(summary.booksDownloaded, "downloaded"))
        if (summary.booksListed > 0u) add("${summary.booksListed} available to download")
        if (summary.booksRemoved > 0u) add("${summary.booksRemoved} removed")
        if (summary.pending > 0u) add("${summary.pending} waiting")
    }
    return if (parts.isEmpty()) {
        "Synced — everything is up to date."
    } else {
        "Synced — ${parts.joinToString(", ")}."
    }
}

fun pendingChangesLabel(pending: UInt): String = when (pending) {
    0u -> "No unsynced changes"
    1u -> "1 change"
    else -> "$pending changes"
}

private val MONTHS = arrayOf(
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN",
    "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
)

/** `lastSyncAt` is Unix seconds; recent syncs read relatively, older ones as `01 JAN 1970` UTC. */
fun formatLastSync(unixSeconds: Long?): String {
    if (unixSeconds == null) return "Never"
    val diff = System.currentTimeMillis() / 1000 - unixSeconds
    return when {
        diff < 60 -> "Just now"
        diff < 3600 -> "${diff / 60} min ago"
        diff < 86400 -> "${diff / 3600} hr ago"
        else -> {
            val calendar = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply {
                timeInMillis = unixSeconds * 1000
            }
            String.format(
                Locale.US,
                "%02d %s %d",
                calendar.get(Calendar.DAY_OF_MONTH),
                MONTHS[calendar.get(Calendar.MONTH)],
                calendar.get(Calendar.YEAR),
            )
        }
    }
}
