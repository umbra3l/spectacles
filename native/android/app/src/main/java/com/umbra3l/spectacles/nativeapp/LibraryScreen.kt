package com.umbra3l.spectacles.nativeapp

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

sealed interface LibraryState {
    data object Loading : LibraryState
    data class Ready(val books: List<Book>, val progress: Map<String, Progress>) : LibraryState
    data class Failed(val message: String) : LibraryState
}

@Composable
fun LibraryApp(core: CoreHolder) {
    val colors = Stillwater.colors
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val covers = remember { CoverCache(core) }
    var state by remember { mutableStateOf<LibraryState>(LibraryState.Loading) }
    var reloadKey by remember { mutableIntStateOf(0) }

    LaunchedEffect(reloadKey) {
        state = LibraryState.Loading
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
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(insets),
        ) {
            LibraryHeader(state)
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
                        onBookClick = {
                            scope.launch {
                                snackbarHostState.currentSnackbarData?.dismiss()
                                snackbarHostState.showSnackbar("Reader is coming in the next build.")
                            }
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun LibraryHeader(state: LibraryState) {
    val colors = Stillwater.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 14.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        Text(
            text = "Library",
            style = StillwaterType.title,
            color = colors.ink,
            modifier = Modifier.weight(1f),
        )
        if (state is LibraryState.Ready) {
            Text(
                text = countLabel(state.books.size),
                style = StillwaterType.count,
                color = colors.ink2,
                modifier = Modifier.padding(bottom = 5.dp),
            )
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
            text = "Importing and syncing are coming in the next build. Your shelf is ready when they arrive.",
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
    onBookClick: () -> Unit,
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
                onClick = onBookClick,
            )
        }
    }
}
