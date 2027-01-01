package com.umbra3l.spectacles.nativeapp

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Collection
import com.umbra3l.spectacles.core.CollectionBook
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.items as listItems

private const val AUTO_SYNC_MIN_INTERVAL_MS = 5_000L
private const val PREFS_NAME = "native_prefs"

sealed interface LibraryState {
    data object Loading : LibraryState
    data class Ready(val books: List<Book>, val progress: Map<String, Progress>) : LibraryState
    data class Failed(val message: String) : LibraryState
}

@Composable
fun LibraryApp(core: CoreHolder, themeSetting: ThemeSetting) {
    val context = LocalContext.current
    val colors = Stillwater.colors
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val covers = remember { CoverCache(core) }
    val sync = remember { SyncState(context, core) }
    val lifecycleOwner = LocalLifecycleOwner.current
    val focusManager = LocalFocusManager.current
    val prefs = remember {
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    }

    var state by remember { mutableStateOf<LibraryState>(LibraryState.Loading) }
    var reloadKey by remember { mutableIntStateOf(0) }
    var showSync by remember { mutableStateOf(false) }
    var syncFromSettings by remember { mutableStateOf(false) }
    var showSettings by remember { mutableStateOf(false) }
    var openBook by remember { mutableStateOf<Book?>(null) }
    var importing by remember { mutableStateOf(false) }
    var downloading by remember { mutableStateOf(emptySet<String>()) }
    var pendingNetworkAction by remember { mutableStateOf<(() -> Unit)?>(null) }
    val lastAutoSyncAt = remember { mutableLongStateOf(0L) }

    var query by rememberSaveable { mutableStateOf("") }
    var searchOpen by rememberSaveable { mutableStateOf(false) }
    var formatFilter by rememberSaveable { mutableStateOf("all") }
    var sortMode by remember { mutableStateOf(SortMode.fromKey(prefs.getString("library_sort", null))) }
    var viewMode by remember { mutableStateOf(LibraryView.fromKey(prefs.getString("library_view", null))) }
    var selecting by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf(emptySet<String>()) }
    var detailHash by remember { mutableStateOf<String?>(null) }
    var removeTarget by remember { mutableStateOf<Book?>(null) }
    var showBulkDelete by remember { mutableStateOf(false) }
    var bulkBusy by remember { mutableStateOf(false) }
    var showCollections by remember { mutableStateOf(false) }
    var collections by remember { mutableStateOf(emptyList<Collection>()) }
    var collectionBooks by remember { mutableStateOf(emptyList<CollectionBook>()) }
    var activeCollectionId by remember { mutableStateOf<String?>(null) }
    var collectionDialog by remember { mutableStateOf<CollectionDialogState?>(null) }
    var deleteCollectionTarget by remember { mutableStateOf<Collection?>(null) }
    var deletingCollection by remember { mutableStateOf(false) }
    var pickerHash by remember { mutableStateOf<String?>(null) }
    var pickerError by remember { mutableStateOf<String?>(null) }
    var membershipBusy by remember { mutableStateOf<String?>(null) }

    fun notify(text: String) {
        scope.launch {
            snackbarHostState.currentSnackbarData?.dismiss()
            snackbarHostState.showSnackbar(text)
        }
    }

    fun exitSelection() {
        selecting = false
        selected = emptySet()
    }

    fun closeSearch() {
        searchOpen = false
        query = ""
        focusManager.clearFocus()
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

    fun downloadBook(book: Book, openWhenDone: Boolean = false) {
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
                    if (openWhenDone) {
                        detailHash = null
                        openBook = updated
                    }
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

    fun openOrDownload(book: Book) {
        if (book.downloaded) {
            detailHash = null
            openBook = book
        } else {
            downloadBook(book, openWhenDone = true)
        }
    }

    fun removeSingle(book: Book) {
        scope.launch {
            try {
                withContext(Dispatchers.IO) { core.get().removeBook(book.hash) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                notify("Could not remove ${bookTitle(book)}: ${e.message ?: "try again."}")
                return@launch
            }
            if (detailHash == book.hash) detailHash = null
            selected = selected - book.hash
            state = when (val current = state) {
                is LibraryState.Ready -> current.copy(
                    books = current.books.filterNot { it.hash == book.hash },
                    progress = current.progress - book.hash,
                )
                else -> current
            }
            reloadKey++
            notify("Removed “${bookTitle(book)}”.")
            runSync(manual = false, quiet = true, debounce = false)
        }
    }

    fun removeSelected() {
        val ready = state as? LibraryState.Ready ?: return
        val targets = ready.books.filter { it.hash in selected }
        if (targets.isEmpty() || bulkBusy) return
        bulkBusy = true
        scope.launch {
            val results = withContext(Dispatchers.IO) {
                val handle = core.get()
                targets.map { book ->
                    try {
                        handle.removeBook(book.hash)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        false
                    }
                }
            }
            val removedHashes = targets.filterIndexed { index, _ -> results.getOrElse(index) { false } }
                .map { it.hash }
                .toSet()
            val failed = targets.size - removedHashes.size
            if (removedHashes.isNotEmpty()) {
                state = when (val current = state) {
                    is LibraryState.Ready -> current.copy(
                        books = current.books.filterNot { it.hash in removedHashes },
                        progress = current.progress.filterKeys { it !in removedHashes },
                    )
                    else -> current
                }
                selected = selected - removedHashes
            }
            bulkBusy = false
            showBulkDelete = false
            if (selected.isEmpty()) exitSelection()
            reloadKey++
            when {
                failed == 0 -> notify(
                    "Deleted ${removedHashes.size} ${if (removedHashes.size == 1) "book" else "books"}.",
                )
                removedHashes.isEmpty() -> notify("Couldn't delete the selected books.")
                else -> notify("Deleted ${removedHashes.size} of ${targets.size} books — $failed failed.")
            }
            runSync(manual = false, quiet = true, debounce = false)
        }
    }

    suspend fun refreshCollections() {
        val loaded = try {
            withContext(Dispatchers.IO) {
                val handle = core.get()
                handle.listCollections() to handle.listCollectionBooks()
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            null
        }
        if (loaded == null) return
        collections = loaded.first
        collectionBooks = loaded.second
        val active = activeCollectionId
        if (active != null && loaded.first.none { it.id == active }) activeCollectionId = null
    }

    fun openCollectionDialog(
        mode: CollectionDialogMode,
        parentId: String? = null,
        collection: Collection? = null,
        addHash: String? = null,
    ) {
        collectionDialog = CollectionDialogState(
            mode = mode,
            id = collection?.id,
            parentId = parentId,
            parentName = parentId?.let { id -> collections.firstOrNull { it.id == id }?.name },
            addHash = addHash,
            name = collection?.name.orEmpty(),
        )
    }

    fun submitCollectionDialog() {
        val dialog = collectionDialog ?: return
        if (dialog.busy) return
        val name = dialog.name.trim()
        if (name.isEmpty()) {
            collectionDialog = dialog.copy(error = "Give this folder a name.")
            return
        }
        if (name.length > 200) {
            collectionDialog = dialog.copy(error = "Folder names can be at most 200 characters.")
            return
        }
        collectionDialog = dialog.copy(busy = true, error = null)
        scope.launch {
            val failure = try {
                withContext(Dispatchers.IO) {
                    val handle = core.get()
                    if (dialog.mode == CollectionDialogMode.Create) {
                        val created = handle.createCollection(name, dialog.parentId)
                        if (dialog.addHash != null) {
                            try {
                                handle.addBookToCollection(created.id, dialog.addHash)
                            } catch (e: CancellationException) {
                                throw e
                            } catch (_: Exception) {
                                // The folder exists; the picker shows the real membership after reload.
                            }
                        }
                    } else {
                        val id = dialog.id
                        if (id == null || !handle.renameCollection(id, name)) {
                            throw IllegalStateException("this folder no longer exists")
                        }
                    }
                }
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message?.trim()?.takeIf { it.isNotEmpty() } ?: "try again."
            }
            if (failure != null) {
                collectionDialog = collectionDialog?.copy(busy = false, error = failure)
                return@launch
            }
            collectionDialog = null
            refreshCollections()
            notify(
                when (dialog.mode) {
                    CollectionDialogMode.Create -> "Created “$name”."
                    CollectionDialogMode.Rename -> "Renamed to “$name”."
                },
            )
            runSync(manual = false, quiet = true, debounce = false)
        }
    }

    fun confirmDeleteCollection() {
        val target = deleteCollectionTarget ?: return
        if (deletingCollection) return
        deletingCollection = true
        scope.launch {
            val failure = try {
                withContext(Dispatchers.IO) { core.get().deleteCollection(target.id) }
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message?.trim()?.takeIf { it.isNotEmpty() } ?: "try again."
            }
            deletingCollection = false
            deleteCollectionTarget = null
            if (failure != null) {
                notify("Could not delete folder: $failure")
                return@launch
            }
            refreshCollections()
            notify("Deleted “${target.name}”. Books stay in your library.")
            runSync(manual = false, quiet = true, debounce = false)
        }
    }

    fun toggleMembership(collectionId: String, hash: String) {
        if (membershipBusy != null) return
        membershipBusy = collectionId
        pickerError = null
        scope.launch {
            val add = collectionBooks.none { it.collectionId == collectionId && it.hash == hash }
            val failure = try {
                withContext(Dispatchers.IO) {
                    val handle = core.get()
                    if (add) {
                        handle.addBookToCollection(collectionId, hash)
                    } else {
                        handle.removeBookFromCollection(collectionId, hash)
                    }
                }
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message?.trim()?.takeIf { it.isNotEmpty() } ?: "try again."
            }
            if (failure == null) {
                refreshCollections()
                runSync(manual = false, quiet = true, debounce = false)
            } else {
                pickerError = "Could not update collection: $failure"
            }
            membershipBusy = null
        }
    }

    fun removeFromActiveCollection(book: Book, collection: Collection) {
        if (membershipBusy != null) return
        membershipBusy = collection.id
        scope.launch {
            val failure = try {
                withContext(Dispatchers.IO) {
                    core.get().removeBookFromCollection(collection.id, book.hash)
                }
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message?.trim()?.takeIf { it.isNotEmpty() } ?: "try again."
            }
            membershipBusy = null
            if (failure != null) {
                notify("Could not update folder: $failure")
                return@launch
            }
            refreshCollections()
            notify("Removed “${bookTitle(book)}” from ${collection.name}.")
            runSync(manual = false, quiet = true, debounce = false)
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
            val (ready, loadedCollections) = withContext(Dispatchers.IO) {
                val handle = core.get()
                val books = handle.listBooks()
                val progress = handle.listProgress().associateBy { it.hash }
                val loaded = try {
                    handle.listCollections() to handle.listCollectionBooks()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    null
                }
                LibraryState.Ready(books = books, progress = progress) to loaded
            }
            loadedCollections?.let { (loadedList, loadedMemberships) ->
                collections = loadedList
                collectionBooks = loadedMemberships
            }
            val active = activeCollectionId
            if (active != null && collections.none { it.id == active }) activeCollectionId = null
            if (selecting) {
                val existing = ready.books.map { it.hash }.toSet()
                selected = selected.intersect(existing)
                if (ready.books.isEmpty()) exitSelection()
            }
            if (detailHash != null && ready.books.none { it.hash == detailHash }) detailHash = null
            if (pickerHash != null && ready.books.none { it.hash == pickerHash }) pickerHash = null
            ready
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
    val ready = state as? LibraryState.Ready
    val detailBook = ready?.books?.firstOrNull { it.hash == detailHash }
    val continueList = if (ready != null) continueBooks(ready.books, ready.progress) else emptyList()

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
                currentBook != null -> ReaderScreen(
                    book = currentBook,
                    core = core,
                    onBack = {
                        openBook = null
                        reloadKey++
                        runSync(manual = false, quiet = true)
                    },
                )
                showCollections -> CollectionsScreen(
                    collections = collections,
                    collectionBooks = collectionBooks,
                    activeCollectionId = activeCollectionId,
                    books = ready?.books.orEmpty(),
                    progress = ready?.progress.orEmpty(),
                    covers = covers,
                    downloading = downloading,
                    onSelectCollection = { activeCollectionId = it },
                    onBack = {
                        showCollections = false
                        activeCollectionId = null
                    },
                    onNewFolder = { parentId ->
                        openCollectionDialog(CollectionDialogMode.Create, parentId = parentId)
                    },
                    onRename = { collection ->
                        openCollectionDialog(CollectionDialogMode.Rename, collection = collection)
                    },
                    onDelete = { deleteCollectionTarget = it },
                    onClickBook = { book -> detailHash = book.hash },
                    onDownloadBook = { book -> downloadBook(book) },
                )
                showSync -> SyncScreen(
                    sync = sync,
                    onBack = {
                        showSync = false
                        if (syncFromSettings) {
                            syncFromSettings = false
                            showSettings = true
                        }
                    },
                    onSignIn = { url, username, password ->
                        authenticate(false, url, username, password)
                    },
                    onRegister = { url, username, password ->
                        authenticate(true, url, username, password)
                    },
                    onSyncNow = { runSync(manual = true) },
                    onSignOut = { scope.launch { sync.signOut() } },
                )
                showSettings -> SettingsScreen(
                    themeSetting = themeSetting,
                    syncConfigured = sync.configured,
                    onBack = { showSettings = false },
                    onOpenSync = {
                        showSettings = false
                        syncFromSettings = true
                        showSync = true
                        scope.launch { sync.refresh() }
                    },
                )
                else -> {
                    BackHandler(enabled = selecting || searchOpen) {
                        if (selecting) exitSelection() else closeSearch()
                    }
                    Box(modifier = Modifier.fillMaxSize()) {
                        Column(modifier = Modifier.fillMaxSize()) {
                            LibraryHeader(
                                count = ready?.books?.size,
                                sync = sync,
                                importing = importing,
                                onImport = { importLauncher.launch(BOOK_IMPORT_MIME_TYPES) },
                                onOpenSync = {
                                    syncFromSettings = false
                                    showSync = true
                                    scope.launch { sync.refresh() }
                                },
                                onOpenSettings = { showSettings = true },
                            )
                            when (val current = state) {
                                LibraryState.Loading -> LoadingState()
                                is LibraryState.Failed -> ErrorState(
                                    current.message,
                                    onRetry = { reloadKey++ },
                                )
                                is LibraryState.Ready -> if (current.books.isEmpty()) {
                                    EmptyState(
                                        onOpenCollections = {
                                            exitSelection()
                                            activeCollectionId = null
                                            showCollections = true
                                        },
                                    )
                                } else {
                                    val visible = filterAndSortBooks(
                                        books = current.books,
                                        query = query,
                                        format = formatFilter,
                                        sort = sortMode,
                                    )
                                    LibraryControls(
                                        books = current.books,
                                        query = query,
                                        searchOpen = searchOpen,
                                        formatFilter = formatFilter,
                                        sortMode = sortMode,
                                        view = viewMode,
                                        selecting = selecting,
                                        onQueryChange = { query = it },
                                        onOpenSearch = { searchOpen = true },
                                        onCloseSearch = { closeSearch() },
                                        onSelectFormat = { formatFilter = it },
                                        onSelectSort = {
                                            sortMode = it
                                            prefs.edit().putString("library_sort", it.key).apply()
                                        },
                                        onSelectView = {
                                            viewMode = it
                                            prefs.edit().putString("library_view", it.key).apply()
                                        },
                                        onEnterSelect = {
                                            selecting = true
                                            selected = emptySet()
                                        },
                                        onOpenCollections = {
                                            exitSelection()
                                            activeCollectionId = null
                                            showCollections = true
                                        },
                                    )
                                    if (visible.isEmpty()) {
                                        NoMatchesState(
                                            query = query,
                                            onClearFilters = {
                                                query = ""
                                                formatFilter = "all"
                                                searchOpen = false
                                                focusManager.clearFocus()
                                            },
                                        )
                                    } else {
                                        val bottomPadding = if (selecting) 140.dp else 28.dp
                                        val hero = if (
                                            !selecting &&
                                            viewMode == LibraryView.Grid &&
                                            formatFilter == "all" &&
                                            query.isBlank()
                                        ) {
                                            continueList.firstOrNull()
                                        } else {
                                            null
                                        }
                                        val onClickBook: (Book) -> Unit = { book ->
                                            if (selecting) {
                                                selected = if (book.hash in selected) {
                                                    selected - book.hash
                                                } else {
                                                    selected + book.hash
                                                }
                                            } else {
                                                detailHash = book.hash
                                            }
                                        }
                                        val onLongClickBook: (Book) -> Unit = { book ->
                                            selecting = true
                                            selected = selected + book.hash
                                        }
                                        if (viewMode == LibraryView.List) {
                                            LibraryList(
                                                books = visible,
                                                progress = current.progress,
                                                covers = covers,
                                                downloading = downloading,
                                                selecting = selecting,
                                                selected = selected,
                                                bottomPadding = bottomPadding,
                                                onClickBook = onClickBook,
                                                onLongClickBook = onLongClickBook,
                                                onDownloadBook = { book -> downloadBook(book) },
                                            )
                                        } else {
                                            LibraryGrid(
                                                books = visible,
                                                progress = current.progress,
                                                covers = covers,
                                                downloading = downloading,
                                                selecting = selecting,
                                                selected = selected,
                                                hero = hero,
                                                heroProgress = hero?.let { current.progress[it.hash] },
                                                bottomPadding = bottomPadding,
                                                onResumeHero = { book -> openOrDownload(book) },
                                                onClickBook = onClickBook,
                                                onLongClickBook = onLongClickBook,
                                                onDownloadBook = { book -> downloadBook(book) },
                                            )
                                        }
                                    }
                                }
                            }
                        }

                        val selectionReady = state as? LibraryState.Ready
                        if (selecting && selectionReady != null && selectionReady.books.isNotEmpty()) {
                            val visibleNow = filterAndSortBooks(
                                books = selectionReady.books,
                                query = query,
                                format = formatFilter,
                                sort = sortMode,
                            )
                            val visibleHashes = visibleNow.map { it.hash }.toSet()
                            val allVisibleSelected =
                                visibleNow.isNotEmpty() && visibleNow.all { it.hash in selected }
                            val selectedBooks = selectionReady.books.filter { it.hash in selected }
                            val shareable = selectedBooks.filter { it.downloaded }
                            SelectionBar(
                                count = selected.size,
                                hasVisible = visibleNow.isNotEmpty(),
                                allVisibleSelected = allVisibleSelected,
                                shareReady = shareable.isNotEmpty(),
                                onToggleAll = {
                                    selected = if (allVisibleSelected) {
                                        selected - visibleHashes
                                    } else {
                                        selected + visibleHashes
                                    }
                                },
                                onShare = {
                                    if (shareable.isEmpty()) {
                                        notify("Download the selected books first to share them.")
                                    } else {
                                        val error = shareBooks(context, shareable)
                                        if (error != null) notify(error)
                                    }
                                },
                                onDelete = { showBulkDelete = true },
                                onCancel = { exitSelection() },
                                modifier = Modifier
                                    .align(Alignment.BottomCenter)
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                            )
                        }
                    }

                }
            }

            // Sheets and dialogs sit above the library, collections and folder views.
            if (currentBook == null && !showSync && !showSettings) {
                val sheetBook = detailBook
                if (sheetBook != null) {
                    val activeCollection = activeCollectionId?.let { id ->
                        collections.firstOrNull { it.id == id }
                    }
                    val inActiveCollection = activeCollection != null &&
                        collectionBooks.any { it.collectionId == activeCollection.id && it.hash == sheetBook.hash }
                    BookDetailsSheet(
                        book = sheetBook,
                        progress = ready?.progress?.get(sheetBook.hash),
                        covers = covers,
                        downloading = sheetBook.hash in downloading,
                        collectionPaths = bookCollectionPaths(collections, collectionBooks, sheetBook.hash),
                        activeCollectionName = activeCollection?.name,
                        inActiveCollection = inActiveCollection,
                        removeFromCollectionBusy = activeCollection != null && membershipBusy == activeCollection.id,
                        onDismiss = { detailHash = null },
                        onRead = { openOrDownload(sheetBook) },
                        onDownload = { downloadBook(sheetBook, openWhenDone = true) },
                        onShare = {
                            val error = shareBooks(context, listOf(sheetBook))
                            if (error != null) notify(error)
                        },
                        onRemove = { removeTarget = sheetBook },
                        onAddToCollection = {
                            detailHash = null
                            pickerError = null
                            pickerHash = sheetBook.hash
                        },
                        onRemoveFromActiveCollection = {
                            if (activeCollection != null) removeFromActiveCollection(sheetBook, activeCollection)
                        },
                    )
                }
                val pickerBook = ready?.books?.firstOrNull { it.hash == pickerHash }
                if (pickerBook != null) {
                    AddToCollectionSheet(
                        bookTitle = bookTitle(pickerBook),
                        flatCollections = flattenCollectionTree(buildCollectionTree(collections)),
                        isMember = { id ->
                            collectionBooks.any { it.collectionId == id && it.hash == pickerBook.hash }
                        },
                        busyCollectionId = membershipBusy,
                        error = pickerError,
                        onToggle = { id -> toggleMembership(id, pickerBook.hash) },
                        onNewFolder = {
                            openCollectionDialog(CollectionDialogMode.Create, addHash = pickerBook.hash)
                        },
                        onDismiss = {
                            pickerHash = null
                            pickerError = null
                        },
                    )
                }
                val target = removeTarget
                if (target != null) {
                    RemoveBookDialog(
                        book = target,
                        onDismiss = { removeTarget = null },
                        onConfirm = {
                            removeTarget = null
                            removeSingle(target)
                        },
                    )
                }
                if (showBulkDelete) {
                    DeleteBooksDialog(
                        count = selected.size,
                        busy = bulkBusy,
                        onDismiss = { if (!bulkBusy) showBulkDelete = false },
                        onConfirm = { removeSelected() },
                    )
                }
                collectionDialog?.let { dialog ->
                    CollectionDialog(
                        state = dialog,
                        onNameChange = { value ->
                            collectionDialog = collectionDialog?.copy(name = value, error = null)
                        },
                        onSubmit = { submitCollectionDialog() },
                        onDismiss = {
                            if (collectionDialog?.busy != true) collectionDialog = null
                        },
                    )
                }
                deleteCollectionTarget?.let { targetCollection ->
                    DeleteCollectionDialog(
                        target = targetCollection,
                        busy = deletingCollection,
                        onDismiss = { if (!deletingCollection) deleteCollectionTarget = null },
                        onConfirm = { confirmDeleteCollection() },
                    )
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
    onOpenSettings: () -> Unit,
) {
    val colors = Stillwater.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 8.dp, top = 12.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "Library",
                style = StillwaterType.title,
                color = colors.ink,
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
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
        Spacer(Modifier.width(2.dp))
        GlyphButton(contentDescription = "Settings", onClick = onOpenSettings) {
            SlidersGlyph(color = colors.ink2, modifier = Modifier.size(18.dp))
        }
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
private fun EmptyState(onOpenCollections: () -> Unit) {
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
        Spacer(Modifier.height(18.dp))
        Row(
            modifier = Modifier
                .clip(RoundedCornerShape(999.dp))
                .background(colors.surface)
                .border(1.dp, colors.lineStrong, RoundedCornerShape(999.dp))
                .clickable(role = Role.Button, onClick = onOpenCollections)
                .semantics(mergeDescendants = true) { contentDescription = "Collections" }
                .heightIn(min = 44.dp)
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FolderGlyph(color = colors.accent, modifier = Modifier.size(15.dp))
            Spacer(Modifier.width(6.dp))
            Text(text = "Collections", style = StillwaterType.button, color = colors.ink)
        }
    }
}

@Composable
private fun LibraryGrid(
    books: List<Book>,
    progress: Map<String, Progress>,
    covers: CoverCache,
    downloading: Set<String>,
    selecting: Boolean,
    selected: Set<String>,
    hero: Book?,
    heroProgress: Progress?,
    bottomPadding: Dp,
    onResumeHero: (Book) -> Unit,
    onClickBook: (Book) -> Unit,
    onLongClickBook: (Book) -> Unit,
    onDownloadBook: (Book) -> Unit,
) {
    LazyVerticalGrid(
        columns = GridCells.Adaptive(minSize = 100.dp),
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = bottomPadding),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        if (hero != null && heroProgress != null) {
            item(key = "continue-hero", span = { GridItemSpan(maxLineSpan) }) {
                ContinueHero(
                    book = hero,
                    progress = heroProgress,
                    covers = covers,
                    downloading = hero.hash in downloading,
                    onResume = { onResumeHero(hero) },
                )
            }
        }
        gridItems(items = books, key = { it.hash }) { book ->
            BookCard(
                book = book,
                progress = progress[book.hash],
                covers = covers,
                downloading = book.hash in downloading,
                selecting = selecting,
                selected = book.hash in selected,
                onClick = { onClickBook(book) },
                onLongClick = { onLongClickBook(book) },
                onDownload = { onDownloadBook(book) },
            )
        }
    }
}

@Composable
private fun LibraryList(
    books: List<Book>,
    progress: Map<String, Progress>,
    covers: CoverCache,
    downloading: Set<String>,
    selecting: Boolean,
    selected: Set<String>,
    bottomPadding: Dp,
    onClickBook: (Book) -> Unit,
    onLongClickBook: (Book) -> Unit,
    onDownloadBook: (Book) -> Unit,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = bottomPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        listItems(items = books, key = { it.hash }) { book ->
            BookRow(
                book = book,
                progress = progress[book.hash],
                covers = covers,
                downloading = book.hash in downloading,
                selecting = selecting,
                selected = book.hash in selected,
                onClick = { onClickBook(book) },
                onLongClick = { onLongClickBook(book) },
                onDownload = { onDownloadBook(book) },
            )
        }
    }
}

@Composable
private fun RemoveBookDialog(book: Book, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    val colors = Stillwater.colors
    val onDanger = if (colors.isDark) Color(0xFF1B0D0B) else Color.White
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RoundedCornerShape(22.dp),
        containerColor = colors.surface,
        titleContentColor = colors.ink,
        textContentColor = colors.ink2,
        title = { Text(text = "Remove from library?", style = StillwaterType.section) },
        text = {
            Text(
                text = "“${bookTitle(book)}” will be removed from your library and synced devices. " +
                    "Files you imported on a computer aren't touched.",
                style = StillwaterType.body,
            )
        },
        confirmButton = {
            Button(
                onClick = onConfirm,
                shape = RoundedCornerShape(999.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = colors.danger,
                    contentColor = onDanger,
                ),
                contentPadding = PaddingValues(horizontal = 18.dp, vertical = 8.dp),
            ) {
                Text(text = "Remove", style = StillwaterType.button)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(text = "Cancel", style = StillwaterType.button, color = colors.ink2)
            }
        },
    )
}

@Composable
private fun DeleteBooksDialog(count: Int, busy: Boolean, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    val colors = Stillwater.colors
    val onDanger = if (colors.isDark) Color(0xFF1B0D0B) else Color.White
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RoundedCornerShape(22.dp),
        containerColor = colors.surface,
        titleContentColor = colors.ink,
        textContentColor = colors.ink2,
        title = {
            Text(
                text = if (count == 1) "Delete book?" else "Delete $count books?",
                style = StillwaterType.section,
            )
        },
        text = {
            Text(
                text = "Removed from your library and synced devices. " +
                    "Files you imported on a computer aren't touched.",
                style = StillwaterType.body,
            )
        },
        confirmButton = {
            Button(
                onClick = onConfirm,
                enabled = !busy && count > 0,
                shape = RoundedCornerShape(999.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = colors.danger,
                    contentColor = onDanger,
                    disabledContainerColor = colors.danger.copy(alpha = 0.5f),
                    disabledContentColor = onDanger,
                ),
                contentPadding = PaddingValues(horizontal = 18.dp, vertical = 8.dp),
            ) {
                if (busy) {
                    CircularProgressIndicator(
                        color = onDanger,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(14.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Text(
                    text = when {
                        busy -> "Deleting…"
                        count == 1 -> "Delete book"
                        else -> "Delete $count books"
                    },
                    style = StillwaterType.button,
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !busy) {
                Text(text = "Cancel", style = StillwaterType.button, color = colors.ink2)
            }
        },
    )
}
