package com.umbra3l.spectacles.nativeapp

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val AUTO_SYNC_MIN_INTERVAL_MS = 5_000L

sealed interface LibraryState {
    data object Loading : LibraryState
    data class Ready(val books: List<Book>, val progress: Map<String, Progress>) : LibraryState
    data class Failed(val message: String) : LibraryState
}

@Composable
fun LibraryApp(core: CoreHolder) {
    val context = LocalContext.current
    val colors = Stillwater.colors
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val covers = remember { CoverCache(core) }
    val sync = remember { SyncState(context, core) }
    val lifecycleOwner = LocalLifecycleOwner.current

    var state by remember { mutableStateOf<LibraryState>(LibraryState.Loading) }
    var reloadKey by remember { mutableIntStateOf(0) }
    var showSync by remember { mutableStateOf(false) }
    var openBook by remember { mutableStateOf<Book?>(null) }
    var importing by remember { mutableStateOf(false) }
    var downloading by remember { mutableStateOf(emptySet<String>()) }
    var pendingNetworkAction by remember { mutableStateOf<(() -> Unit)?>(null) }
    val lastAutoSyncAt = remember { mutableLongStateOf(0L) }

    fun notify(text: String) {
        scope.launch {
            snackbarHostState.currentSnackbarData?.dismiss()
            snackbarHostState.showSnackbar(text)
        }
    }

    // Android 17+ blocks LAN traffic until ACCESS_LOCAL_NETWORK is granted, so
    // network actions run through this gate (a no-op on older releases).
    val networkPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        val action = pendingNetworkAction
        pendingNetworkAction = null
        if (granted) {
            action?.invoke()
        } else if (action != null) {
            notify("Local network access is off — allow it in Android Settings to reach your server.")
        }
    }

    fun ensureLocalNetwork(action: () -> Unit) {
        val granted = Build.VERSION.SDK_INT < 37 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) ==
            PackageManager.PERMISSION_GRANTED
        if (granted) {
            action()
        } else {
            pendingNetworkAction = action
            networkPermissionLauncher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        }
    }

    fun runSync(manual: Boolean, quiet: Boolean = false, debounce: Boolean = !manual) {
        if (!sync.configured || sync.busy || sync.syncing || pendingNetworkAction != null) return
        val now = SystemClock.elapsedRealtime()
        if (debounce && now - lastAutoSyncAt.longValue < AUTO_SYNC_MIN_INTERVAL_MS) return
        lastAutoSyncAt.longValue = now
        ensureLocalNetwork {
            scope.launch {
                val summary = sync.syncNow()
                if (summary != null) {
                    reloadKey++
                } else if (!manual && !quiet) {
                    notify(sync.error ?: "Sync failed. Check your server and connection.")
                }
            }
        }
    }

    fun authenticate(register: Boolean, serverUrl: String, username: String, password: String) {
        if (sync.busy || sync.syncing) return
        ensureLocalNetwork {
            scope.launch {
                val ok = if (register) {
                    sync.register(serverUrl, username, password)
                } else {
                    sync.signIn(serverUrl, username, password)
                }
                if (ok) reloadKey++
            }
        }
    }

    fun downloadBook(book: Book) {
        if (book.hash in downloading) return
        ensureLocalNetwork {
            downloading = downloading + book.hash
            scope.launch {
                try {
                    val updated = withContext(Dispatchers.IO) { core.get().downloadBook(book.hash) }
                    state = when (val current = state) {
                        is LibraryState.Ready -> current.copy(
                            books = current.books.map { if (it.hash == updated.hash) updated else it },
                        )
                        else -> current
                    }
                    notify("Downloaded ${bookTitle(updated)} — available offline.")
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    notify("Could not download ${bookTitle(book)}: ${e.message ?: "try again."}")
                } finally {
                    downloading = downloading - book.hash
                }
            }
        }
    }

    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        importing = true
        scope.launch {
            try {
                val summary = withContext(Dispatchers.IO) {
                    val handle = core.get()
                    val paths = uris.map { uri -> copyPickedBook(context, uri) }
                    handle.importFiles(paths)
                }
                reloadKey++
                val parts = buildList {
                    add("Imported ${summary.imported} ${if (summary.imported == 1u) "book" else "books"}")
                    if (summary.alreadyPresent > 0u) {
                        add("${summary.alreadyPresent} already in your library")
                    }
                }
                notify(parts.joinToString(" — "))
                runSync(manual = false, quiet = true, debounce = false)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                notify("Could not import: ${e.message ?: "try again."}")
            } finally {
                importing = false
            }
        }
    }

    LaunchedEffect(reloadKey) {
        if (state !is LibraryState.Ready) state = LibraryState.Loading
        state = try {
            withContext(Dispatchers.IO) {
                val handle = core.get()
                LibraryState.Ready(
                    books = handle.listBooks(),
                    progress = handle.listProgress().associateBy { it.hash },
                )
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            LibraryState.Failed(e.message ?: "Could not open your library.")
        }
    }

    LaunchedEffect(Unit) { sync.refresh() }

    // Auto-sync on launch (once the stored status says sync is configured).
    LaunchedEffect(sync.configured) {
        if (sync.configured) runSync(manual = false)
    }

    // Auto-sync on resume; runSync's interval keeps resume bursts to one sync.
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) runSync(manual = false)
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val currentBook = openBook
    Scaffold(
        containerColor = colors.canvas,
        snackbarHost = {
            SnackbarHost(snackbarHostState) { data ->
                Snackbar(
                    snackbarData = data,
                    shape = RoundedCornerShape(12.dp),
                    containerColor = colors.ink,
                    contentColor = colors.canvas,
                    actionColor = colors.accent,
                )
            }
        },
    ) { insets ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(insets),
        ) {
            when {
                showSync -> SyncScreen(
                    sync = sync,
                    onBack = { showSync = false },
                    onSignIn = { url, username, password ->
                        authenticate(false, url, username, password)
                    },
                    onRegister = { url, username, password ->
                        authenticate(true, url, username, password)
                    },
                    onSyncNow = { runSync(manual = true) },
                    onSignOut = { scope.launch { sync.signOut() } },
                )
                currentBook != null -> ReaderScreen(
                    book = currentBook,
                    core = core,
                    onBack = {
                        openBook = null
                        reloadKey++
                        runSync(manual = false, quiet = true)
                    },
                )
                else -> Column(modifier = Modifier.fillMaxSize()) {
                    LibraryHeader(
                        count = (state as? LibraryState.Ready)?.books?.size,
                        sync = sync,
                        importing = importing,
                        onImport = { importLauncher.launch(BOOK_IMPORT_MIME_TYPES) },
                        onOpenSync = {
                            showSync = true
                            scope.launch { sync.refresh() }
                        },
                    )
                    when (val current = state) {
                        LibraryState.Loading -> LoadingState()
                        is LibraryState.Failed -> ErrorState(current.message, onRetry = { reloadKey++ })
                        is LibraryState.Ready -> if (current.books.isEmpty()) {
                            EmptyState()
                        } else {
                            LibraryGrid(
                                books = current.books,
                                progress = current.progress,
                                covers = covers,
                                downloading = downloading,
                                onClickBook = { book ->
                                    if (book.downloaded) openBook = book else downloadBook(book)
                                },
                                onDownloadBook = { book -> downloadBook(book) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LibraryHeader(
    count: Int?,
    sync: SyncState,
    importing: Boolean,
    onImport: () -> Unit,
    onOpenSync: () -> Unit,
) {
    val colors = Stillwater.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 16.dp, top = 12.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "Library",
                style = StillwaterType.title,
                color = colors.ink,
                maxLines = 1,
            )
            if (count != null) {
                Text(
                    text = countLabel(count),
                    style = StillwaterType.count,
                    color = colors.ink2,
                    modifier = Modifier.padding(top = 1.dp),
                )
            }
        }
        ImportPill(importing = importing, onClick = onImport)
        Spacer(Modifier.width(8.dp))
        SyncPill(sync = sync, onClick = onOpenSync)
    }
}

@Composable
private fun ImportPill(importing: Boolean, onClick: () -> Unit) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .clickable(enabled = !importing, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Import books" }
            .heightIn(min = 44.dp)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (importing) {
            CircularProgressIndicator(
                color = colors.ink2,
                strokeWidth = 2.dp,
                modifier = Modifier.size(12.dp),
            )
        } else {
            Text(text = "+", style = StillwaterType.button, color = colors.ink2)
        }
        Spacer(Modifier.width(5.dp))
        Text(text = "Import", style = StillwaterType.button, color = colors.ink)
    }
}

@Composable
private fun SyncPill(sync: SyncState, onClick: () -> Unit) {
    val colors = Stillwater.colors
    val info = sync.info
    val configured = info?.configured == true
    val syncing = sync.syncing || sync.busy
    val pending = info?.pending ?: 0u
    val shape = RoundedCornerShape(999.dp)
    val background = if (configured) colors.accentSoft else colors.surface
    val foreground = if (configured) colors.accent else colors.ink2
    Row(
        modifier = Modifier
            .clip(shape)
            .background(background)
            .then(if (configured) Modifier else Modifier.border(1.dp, colors.lineStrong, shape))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Sync & account" }
            .heightIn(min = 44.dp)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (syncing) {
            CircularProgressIndicator(
                color = foreground,
                strokeWidth = 2.dp,
                modifier = Modifier.size(12.dp),
            )
        } else if (configured) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(foreground),
            )
        }
        if (syncing || configured) Spacer(Modifier.width(6.dp))
        Text(text = "Sync", style = StillwaterType.button, color = foreground)
        if (configured && pending > 0u && !syncing) {
            Spacer(Modifier.width(6.dp))
            Box(
                modifier = Modifier
                    .clip(CircleShape)
                    .background(foreground)
                    .padding(horizontal = 5.dp, vertical = 1.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(text = pending.toString(), style = StillwaterType.meta, color = background)
            }
        }
    }
}

private fun countLabel(count: Int): String = if (count == 1) "1 book" else "$count books"

@Composable
private fun LoadingState() {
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
private fun ErrorState(message: String, onRetry: () -> Unit) {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            text = "Couldn't open your library",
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

@Composable
private fun EmptyState() {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 40.dp),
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
                text = "Aa",
                style = StillwaterType.emptyGlyph,
                color = colors.accent,
            )
        }
        Spacer(Modifier.height(20.dp))
        Text(
            text = "No books yet",
            style = StillwaterType.section,
            color = colors.ink,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = "Import files from this device, or sign in to sync your library across devices.",
            style = StillwaterType.body,
            color = colors.ink2,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 280.dp),
        )
    }
}

@Composable
private fun LibraryGrid(
    books: List<Book>,
    progress: Map<String, Progress>,
    covers: CoverCache,
    downloading: Set<String>,
    onClickBook: (Book) -> Unit,
    onDownloadBook: (Book) -> Unit,
) {
    LazyVerticalGrid(
        columns = GridCells.Adaptive(minSize = 100.dp),
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 28.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        items(items = books, key = { it.hash }) { book ->
            BookCard(
                book = book,
                progress = progress[book.hash],
                covers = covers,
                downloading = book.hash in downloading,
                onClick = { onClickBook(book) },
                onDownload = { onDownloadBook(book) },
            )
        }
    }
}
