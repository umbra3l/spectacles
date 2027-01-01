package com.umbra3l.spectacles.nativeapp

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Collection
import com.umbra3l.spectacles.core.CollectionBook
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

/**
 * Full-screen folder browser: the indented tree of all collections at the root,
 * or one folder with breadcrumbs, subfolders and its books (including subfolders).
 */
@Composable
fun CollectionsScreen(
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
    activeCollectionId: String?,
    books: List<Book>,
    progress: Map<String, Progress>,
    covers: CoverCache,
    downloading: Set<String>,
    onSelectCollection: (String?) -> Unit,
    onBack: () -> Unit,
    onNewFolder: (parentId: String?) -> Unit,
    onRename: (Collection) -> Unit,
    onDelete: (Collection) -> Unit,
    onClickBook: (Book) -> Unit,
    onDownloadBook: (Book) -> Unit,
) {
    BackHandler {
        if (activeCollectionId != null) onSelectCollection(null) else onBack()
    }
    val active = activeCollectionId?.let { id -> collections.firstOrNull { it.id == id } }
    if (active == null) {
        CollectionsRoot(
            collections = collections,
            collectionBooks = collectionBooks,
            onBack = onBack,
            onOpen = { onSelectCollection(it) },
            onNewFolder = onNewFolder,
            onRename = onRename,
            onDelete = onDelete,
        )
    } else {
        FolderView(
            active = active,
            collections = collections,
            collectionBooks = collectionBooks,
            books = books,
            progress = progress,
            covers = covers,
            downloading = downloading,
            onSelectCollection = onSelectCollection,
            onNewFolder = onNewFolder,
            onRename = onRename,
            onDelete = onDelete,
            onClickBook = onClickBook,
            onDownloadBook = onDownloadBook,
        )
    }
}

@Composable
private fun CollectionsRoot(
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
    onBack: () -> Unit,
    onOpen: (String) -> Unit,
    onNewFolder: (parentId: String?) -> Unit,
    onRename: (Collection) -> Unit,
    onDelete: (Collection) -> Unit,
) {
    val colors = Stillwater.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 12.dp, end = 16.dp, top = 10.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BackButton(onBack)
        Spacer(Modifier.width(6.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "Collections",
                style = StillwaterType.title,
                color = colors.ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = folderCountLabel(collections.size),
                style = StillwaterType.count,
                color = colors.ink2,
                modifier = Modifier.padding(top = 1.dp),
            )
        }
        Spacer(Modifier.width(8.dp))
        PillButton(label = "New folder", onClick = { onNewFolder(null) }, primary = true)
    }
    if (collections.isEmpty()) {
        CollectionsEmpty(onNewFolder = { onNewFolder(null) })
        return
    }
    val flat = remember(collections) { flattenCollectionTree(buildCollectionTree(collections)) }
    val counts = remember(collections, collectionBooks) {
        collectionBookCounts(collections, collectionBooks)
    }
    val childCounts = remember(collections) {
        collections.filter { it.parentId != it.id }.groupingBy { it.parentId }.eachCount()
    }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item(key = "hint") {
            Text(
                text = "Folders group books without moving the files on your device.",
                style = StillwaterType.meta,
                color = colors.ink3,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
            )
        }
        items(items = flat, key = { it.collection.id }) { row ->
            val collection = row.collection
            CollectionRow(
                collection = collection,
                bookCount = counts[collection.id] ?: 0,
                childCount = childCounts[collection.id] ?: 0,
                depth = row.depth,
                onOpen = { onOpen(collection.id) },
                onNewSubfolder = { onNewFolder(collection.id) },
                onRename = { onRename(collection) },
                onDelete = { onDelete(collection) },
            )
        }
    }
}

@Composable
private fun CollectionsEmpty(onNewFolder: () -> Unit) {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 36.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            modifier = Modifier
                .size(64.dp)
                .clip(CircleShape)
                .background(colors.accentSoft),
            contentAlignment = Alignment.Center,
        ) {
            FolderGlyph(color = colors.accent, modifier = Modifier.size(28.dp))
        }
        Spacer(Modifier.height(16.dp))
        Text(text = "No collections yet", style = StillwaterType.section, color = colors.ink)
        Spacer(Modifier.height(8.dp))
        Text(
            text = "Folders group books without moving the files on your device. " +
                "Make one, then add books from any book’s details.",
            style = StillwaterType.body,
            color = colors.ink2,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 280.dp),
        )
        Spacer(Modifier.height(18.dp))
        PillButton(label = "New folder", onClick = onNewFolder, primary = true)
    }
}

@Composable
private fun CollectionRow(
    collection: Collection,
    bookCount: Int,
    childCount: Int,
    depth: Int,
    onOpen: () -> Unit,
    onNewSubfolder: () -> Unit,
    onRename: () -> Unit,
    onDelete: () -> Unit,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(14.dp)
    var menuOpen by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = (minOf(depth, 4) * 16).dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.line, shape)
            .clickable(role = Role.Button, onClick = onOpen)
            .heightIn(min = 60.dp)
            .padding(start = 12.dp, end = 2.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(36.dp)
                .clip(CircleShape)
                .background(colors.accentSoft),
            contentAlignment = Alignment.Center,
        ) {
            FolderGlyph(color = colors.accent, modifier = Modifier.size(17.dp))
        }
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = collection.name,
                style = StillwaterType.button,
                color = colors.ink,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = collectionMeta(bookCount, childCount),
                style = StillwaterType.meta,
                color = colors.ink2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box {
            GlyphButton(
                contentDescription = "Actions for ${collection.name}",
                onClick = { menuOpen = true },
            ) {
                DotsGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
            }
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                DropdownMenuItem(
                    text = { Text("New subfolder", style = StillwaterType.body, color = colors.ink) },
                    onClick = {
                        menuOpen = false
                        onNewSubfolder()
                    },
                )
                DropdownMenuItem(
                    text = { Text("Rename", style = StillwaterType.body, color = colors.ink) },
                    onClick = {
                        menuOpen = false
                        onRename()
                    },
                )
                DropdownMenuItem(
                    text = { Text("Delete", style = StillwaterType.body, color = colors.danger) },
                    onClick = {
                        menuOpen = false
                        onDelete()
                    },
                )
            }
        }
    }
}

@Composable
private fun FolderView(
    active: Collection,
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
    books: List<Book>,
    progress: Map<String, Progress>,
    covers: CoverCache,
    downloading: Set<String>,
    onSelectCollection: (String?) -> Unit,
    onNewFolder: (parentId: String?) -> Unit,
    onRename: (Collection) -> Unit,
    onDelete: (Collection) -> Unit,
    onClickBook: (Book) -> Unit,
    onDownloadBook: (Book) -> Unit,
) {
    val colors = Stillwater.colors
    val path = remember(collections, active.id) { collectionPath(collections, active.id) }
    val children = remember(collections, active.id) { collectionChildren(collections, active.id) }
    val counts = remember(collections, collectionBooks) {
        collectionBookCounts(collections, collectionBooks)
    }
    val folderBooks = remember(collections, collectionBooks, books, active.id) {
        val hashes = collectionBookHashes(collections, collectionBooks, active.id).toSet()
        books.filter { it.hash in hashes }
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 12.dp, end = 16.dp, top = 10.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BackButton(onClick = { onSelectCollection(null) })
        Spacer(Modifier.width(6.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = active.name,
                style = StillwaterType.title,
                color = colors.ink,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "${bookCountLabel(folderBooks.size)} in this folder and its subfolders",
                style = StillwaterType.count,
                color = colors.ink2,
                modifier = Modifier.padding(top = 1.dp),
            )
        }
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Crumb(label = "Collections", current = false, onClick = { onSelectCollection(null) })
        for ((index, item) in path.withIndex()) {
            Text(
                text = "/",
                style = StillwaterType.count,
                color = colors.ink3,
                modifier = Modifier.padding(horizontal = 2.dp),
            )
            val current = index == path.lastIndex
            Crumb(
                label = item.name,
                current = current,
                onClick = if (current) null else ({ onSelectCollection(item.id) }),
            )
        }
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PillButton(label = "New subfolder", onClick = { onNewFolder(active.id) }, primary = true)
        PillButton(label = "Rename", onClick = { onRename(active) })
        PillButton(label = "Delete", onClick = { onDelete(active) }, danger = true)
    }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 4.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (children.isNotEmpty()) {
            item(key = "children") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(items = children, key = { it.id }) { child ->
                        FolderChip(
                            name = child.name,
                            count = counts[child.id] ?: 0,
                            onClick = { onSelectCollection(child.id) },
                        )
                    }
                }
            }
        }
        if (folderBooks.isEmpty()) {
            item(key = "empty") {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 32.dp, vertical = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = "No books in this folder yet",
                        style = StillwaterType.section,
                        color = colors.ink,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = "Open a book’s details and choose Add to collection.",
                        style = StillwaterType.body,
                        color = colors.ink2,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        } else {
            items(items = folderBooks, key = { it.hash }) { book ->
                Box(modifier = Modifier.padding(horizontal = 16.dp)) {
                    BookRow(
                        book = book,
                        progress = progress[book.hash],
                        covers = covers,
                        downloading = book.hash in downloading,
                        selecting = false,
                        selected = false,
                        onClick = { onClickBook(book) },
                        onLongClick = null,
                        onDownload = { onDownloadBook(book) },
                    )
                }
            }
        }
    }
}

@Composable
private fun Crumb(label: String, current: Boolean, onClick: (() -> Unit)?) {
    val colors = Stillwater.colors
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(8.dp))
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = 44.dp)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = if (current) {
                StillwaterType.count.copy(fontWeight = FontWeight.SemiBold)
            } else {
                StillwaterType.count
            },
            color = if (current) colors.ink else colors.accent,
            maxLines = 1,
        )
    }
}

@Composable
private fun FolderChip(name: String, count: Int, onClick: () -> Unit) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = "Open $name, ${bookCountLabel(count)}"
            }
            .heightIn(min = 44.dp)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FolderGlyph(color = colors.accent, modifier = Modifier.size(14.dp))
        Spacer(Modifier.width(6.dp))
        Text(
            text = name,
            style = StillwaterType.button,
            color = colors.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.widthIn(max = 200.dp),
        )
        Spacer(Modifier.width(6.dp))
        Text(text = count.toString(), style = StillwaterType.meta, color = colors.ink2)
    }
}

/** Stillwater pill button shared by the collections screens and the picker sheet. */
@Composable
fun PillButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    danger: Boolean = false,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    val background = if (primary) colors.accent else colors.surface
    val foreground = when {
        primary -> colors.onAccent
        danger -> colors.danger
        else -> colors.ink
    }
    Box(
        modifier = modifier
            .clip(shape)
            .background(background)
            .then(
                when {
                    primary -> Modifier
                    danger -> Modifier.border(1.dp, colors.danger.copy(alpha = 0.45f), shape)
                    else -> Modifier.border(1.dp, colors.lineStrong, shape)
                },
            )
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 44.dp)
            .padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = label, style = StillwaterType.button, color = foreground, maxLines = 1)
    }
}

private fun folderCountLabel(count: Int): String = if (count == 1) "1 folder" else "$count folders"

private fun bookCountLabel(count: Int): String = if (count == 1) "1 book" else "$count books"

private fun collectionMeta(books: Int, folders: Int): String =
    "${bookCountLabel(books)} · ${folderCountLabel(folders)}"
