package com.umbra3l.spectacles.nativeapp

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

/**
 * Search, sort, view toggle, Select entry and the scrollable format chips above
 * the library content.
 */
@Composable
fun LibraryControls(
    books: List<Book>,
    query: String,
    searchOpen: Boolean,
    formatFilter: String,
    sortMode: SortMode,
    view: LibraryView,
    selecting: Boolean,
    onQueryChange: (String) -> Unit,
    onOpenSearch: () -> Unit,
    onCloseSearch: () -> Unit,
    onSelectFormat: (String) -> Unit,
    onSelectSort: (SortMode) -> Unit,
    onSelectView: (LibraryView) -> Unit,
    onEnterSelect: () -> Unit,
    onOpenCollections: () -> Unit,
) {
    val colors = Stillwater.colors
    val counts = formatCounts(books)

    Column(modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        if (searchOpen) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SearchField(query = query, onQueryChange = onQueryChange, modifier = Modifier.weight(1f))
                Spacer(Modifier.width(6.dp))
                GlyphButton(contentDescription = "Close search", onClick = onCloseSearch) {
                    CloseGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
                }
            }
        } else {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                GlyphButton(contentDescription = "Search books", onClick = onOpenSearch) {
                    SearchGlyph(color = colors.ink2, modifier = Modifier.size(17.dp))
                }
                SortControl(sort = sortMode, onSelect = onSelectSort)
                ViewToggle(view = view, onChange = onSelectView)
                Spacer(Modifier.weight(1f))
                GlyphButton(contentDescription = "Collections", onClick = onOpenCollections) {
                    FolderGlyph(color = colors.accent, modifier = Modifier.size(18.dp))
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LazyRow(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(start = 16.dp, end = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(items = FORMAT_FILTERS, key = { it }) { format ->
                    val count = if (format == "all") books.size else counts[format] ?: 0
                    FormatChip(
                        label = formatFilterLabel(format),
                        count = count,
                        selected = format == formatFilter,
                        onClick = { onSelectFormat(format) },
                    )
                }
            }
            if (!selecting) {
                ToolbarPill(
                    onClick = onEnterSelect,
                    contentDescription = "Select books",
                    modifier = Modifier.padding(end = 16.dp),
                ) {
                    Text(text = "Select", style = StillwaterType.button, color = colors.ink)
                }
            }
        }
    }
}

@Composable
private fun SearchField(query: String, onQueryChange: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        try {
            focusRequester.requestFocus()
        } catch (_: Exception) {
            // Focus is best-effort; the field stays usable when the keyboard does not open.
        }
    }
    Row(
        modifier = modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .heightIn(min = 44.dp)
            .padding(start = 12.dp, end = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SearchGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            if (query.isEmpty()) {
                Text(
                    text = "Search titles",
                    style = StillwaterType.body,
                    color = colors.ink3,
                    maxLines = 1,
                )
            }
            BasicTextField(
                value = query,
                onValueChange = onQueryChange,
                singleLine = true,
                textStyle = StillwaterType.body.copy(color = colors.ink),
                cursorBrush = SolidColor(colors.accent),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focusRequester),
            )
        }
        if (query.isNotEmpty()) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(CircleShape)
                    .clickable(role = Role.Button, onClick = { onQueryChange("") })
                    .semantics(mergeDescendants = true) { contentDescription = "Clear search" },
                contentAlignment = Alignment.Center,
            ) {
                CloseGlyph(color = colors.ink2, modifier = Modifier.size(13.dp))
            }
        }
    }
}

@Composable
private fun ToolbarPill(
    onClick: () -> Unit,
    contentDescription: String,
    modifier: Modifier = Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { this.contentDescription = contentDescription }
            .heightIn(min = 44.dp)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
private fun SortControl(sort: SortMode, onSelect: (SortMode) -> Unit) {
    val colors = Stillwater.colors
    var open by remember { mutableStateOf(false) }
    Box {
        ToolbarPill(
            onClick = { open = true },
            contentDescription = "Sort books: ${sort.label}",
        ) {
            Text(text = sort.label, style = StillwaterType.button, color = colors.ink)
            Spacer(Modifier.width(4.dp))
            ChevronDownGlyph(color = colors.ink2, modifier = Modifier.size(10.dp))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            SortMode.entries.forEach { mode ->
                DropdownMenuItem(
                    text = {
                        Text(
                            text = mode.label,
                            style = StillwaterType.body,
                            color = if (mode == sort) colors.accent else colors.ink,
                        )
                    },
                    onClick = {
                        open = false
                        onSelect(mode)
                    },
                )
            }
        }
    }
}

@Composable
private fun ViewToggle(view: LibraryView, onChange: (LibraryView) -> Unit) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .height(44.dp)
            .padding(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ViewSegment(
            selected = view == LibraryView.Grid,
            description = "Grid view",
            onClick = { onChange(LibraryView.Grid) },
        ) { color -> GridGlyph(color = color, modifier = Modifier.size(16.dp)) }
        ViewSegment(
            selected = view == LibraryView.List,
            description = "List view",
            onClick = { onChange(LibraryView.List) },
        ) { color -> ListGlyph(color = color, modifier = Modifier.size(16.dp)) }
    }
}

@Composable
private fun ViewSegment(
    selected: Boolean,
    description: String,
    onClick: () -> Unit,
    glyph: @Composable (Color) -> Unit,
) {
    val colors = Stillwater.colors
    Box(
        modifier = Modifier
            .size(width = 38.dp, height = 40.dp)
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) colors.accentSoft else Color.Transparent)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = description
                this.selected = selected
            },
        contentAlignment = Alignment.Center,
    ) {
        glyph(if (selected) colors.accent else colors.ink2)
    }
}

@Composable
private fun FormatChip(label: String, count: Int, selected: Boolean, onClick: () -> Unit) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(if (selected) colors.accent else colors.surface)
            .then(if (selected) Modifier else Modifier.border(1.dp, colors.lineStrong, shape))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = "$label, $count ${if (count == 1) "book" else "books"}"
                this.selected = selected
            }
            .heightIn(min = 44.dp)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = StillwaterType.button,
            color = if (selected) colors.onAccent else colors.ink,
        )
        Spacer(Modifier.width(6.dp))
        Text(
            text = count.toString(),
            style = StillwaterType.meta,
            color = if (selected) colors.onAccent.copy(alpha = 0.85f) else colors.ink2,
        )
    }
}

@Composable
fun ContinueHero(
    book: Book,
    progress: Progress,
    covers: CoverCache,
    downloading: Boolean,
    onResume: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(18.dp)
    val title = bookTitle(book)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .clickable(role = Role.Button, onClick = onResume)
            .semantics(mergeDescendants = true) { contentDescription = "Resume $title" }
            .padding(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(modifier = Modifier.width(78.dp).aspectRatio(2f / 3f)) {
                CoverArt(
                    book = book,
                    covers = covers,
                    modifier = Modifier.fillMaxSize(),
                    shape = RoundedCornerShape(10.dp),
                )
                if (!book.downloaded) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(4.dp)
                            .size(22.dp)
                            .clip(CircleShape)
                            .background(colors.raised.copy(alpha = 0.94f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        DownloadGlyph(color = colors.accent, modifier = Modifier.size(12.dp))
                    }
                }
            }
            Spacer(Modifier.width(14.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "CONTINUE READING",
                    style = StillwaterType.meta.copy(letterSpacing = 1.2.sp),
                    color = colors.accent,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = title,
                    style = StillwaterType.bookTitle.copy(fontSize = 19.sp, lineHeight = 24.sp),
                    color = colors.ink,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "${formatName(book.format)} · ${percentLabel(progress.percent)} read",
                    style = StillwaterType.meta,
                    color = colors.ink2,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(8.dp))
                ReadingProgress(percent = progress.percent, height = 5.dp)
                Spacer(Modifier.height(12.dp))
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(colors.accent)
                        .heightIn(min = 44.dp)
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (downloading) {
                        CircularProgressIndicator(
                            color = colors.onAccent,
                            strokeWidth = 2.dp,
                            modifier = Modifier.size(14.dp),
                        )
                        Spacer(Modifier.width(7.dp))
                        Text(text = "Downloading…", style = StillwaterType.button, color = colors.onAccent)
                    } else {
                        PlayGlyph(color = colors.onAccent, modifier = Modifier.size(12.dp))
                        Spacer(Modifier.width(7.dp))
                        Text(text = "Resume", style = StillwaterType.button, color = colors.onAccent)
                    }
                }
            }
        }
    }
}

@Composable
fun NoMatchesState(query: String, onClearFilters: () -> Unit) {
    val colors = Stillwater.colors
    val message = if (query.isNotBlank()) {
        "No books match “${query.trim()}”."
    } else {
        "No books match."
    }
    Column(
        modifier = Modifier.fillMaxSize().padding(horizontal = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            text = message,
            style = StillwaterType.body,
            color = colors.ink2,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(8.dp))
        Box(
            modifier = Modifier
                .clip(RoundedCornerShape(999.dp))
                .clickable(role = Role.Button, onClick = onClearFilters)
                .heightIn(min = 44.dp)
                .padding(horizontal = 14.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(text = "Clear filters", style = StillwaterType.button, color = colors.accent)
        }
    }
}

@Composable
fun SelectionBar(
    count: Int,
    hasVisible: Boolean,
    allVisibleSelected: Boolean,
    shareReady: Boolean,
    onToggleAll: () -> Unit,
    onShare: () -> Unit,
    onDelete: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(20.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .shadow(8.dp, shape, ambientColor = colors.coverShadow, spotColor = colors.coverShadow)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.lineStrong, shape)
            .padding(start = 14.dp, end = 6.dp, top = 2.dp, bottom = 10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "$count selected",
                style = StillwaterType.button,
                color = colors.ink,
                modifier = Modifier.weight(1f),
            )
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(999.dp))
                    .clickable(enabled = hasVisible, role = Role.Button, onClick = onToggleAll)
                    .heightIn(min = 44.dp)
                    .padding(horizontal = 10.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (allVisibleSelected) "Clear" else "Select all",
                    style = StillwaterType.button,
                    color = if (hasVisible) colors.accent else colors.ink3,
                )
            }
            GlyphButton(contentDescription = "Cancel selection", onClick = onCancel) {
                CloseGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
            }
        }
        Row(
            modifier = Modifier.padding(end = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SelectionAction(
                label = "Share",
                enabled = count > 0,
                muted = !shareReady,
                onClick = onShare,
                modifier = Modifier.weight(1f),
            ) { color, modifier -> ShareGlyph(color = color, modifier = modifier) }
            SelectionAction(
                label = "Delete",
                enabled = count > 0,
                danger = true,
                onClick = onDelete,
                modifier = Modifier.weight(1f),
            ) { color, modifier -> TrashGlyph(color = color, modifier = modifier) }
        }
    }
}

@Composable
private fun SelectionAction(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    muted: Boolean = false,
    danger: Boolean = false,
    glyph: @Composable (Color, Modifier) -> Unit,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(999.dp)
    val onDanger = if (colors.isDark) Color(0xFF1B0D0B) else Color.White
    val background = when {
        danger -> colors.danger
        else -> colors.surface
    }
    val foreground = when {
        !enabled -> colors.ink3
        danger -> onDanger
        muted -> colors.ink2
        else -> colors.ink
    }
    Row(
        modifier = modifier
            .clip(shape)
            .background(if (enabled) background else background.copy(alpha = 0.5f))
            .then(if (danger) Modifier else Modifier.border(1.dp, colors.lineStrong, shape))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 44.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        glyph(foreground, Modifier.size(15.dp))
        Spacer(Modifier.width(7.dp))
        Text(text = label, style = StillwaterType.button, color = foreground)
    }
}
