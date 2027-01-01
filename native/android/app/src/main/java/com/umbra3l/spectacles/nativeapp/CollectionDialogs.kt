package com.umbra3l.spectacles.nativeapp

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.core.Collection
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

enum class CollectionDialogMode { Create, Rename }

/** State for the Create/Rename folder dialog; [addHash] auto-adds that book to a new folder. */
data class CollectionDialogState(
    val mode: CollectionDialogMode,
    val id: String? = null,
    val parentId: String? = null,
    val parentName: String? = null,
    val addHash: String? = null,
    val name: String = "",
    val busy: Boolean = false,
    val error: String? = null,
)

@Composable
fun CollectionDialog(
    state: CollectionDialogState,
    onNameChange: (String) -> Unit,
    onSubmit: () -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = Stillwater.colors
    val title = when (state.mode) {
        CollectionDialogMode.Create -> if (state.parentName != null) "New subfolder" else "New folder"
        CollectionDialogMode.Rename -> "Rename folder"
    }
    AlertDialog(
        onDismissRequest = { if (!state.busy) onDismiss() },
        shape = RoundedCornerShape(22.dp),
        containerColor = colors.surface,
        titleContentColor = colors.ink,
        textContentColor = colors.ink2,
        title = { Text(text = title, style = StillwaterType.section) },
        text = {
            Column {
                if (state.mode == CollectionDialogMode.Create && state.parentName != null) {
                    Text(
                        text = "Inside ${state.parentName}",
                        style = StillwaterType.meta,
                        color = colors.ink2,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                OutlinedTextField(
                    value = state.name,
                    onValueChange = onNameChange,
                    enabled = !state.busy,
                    singleLine = true,
                    isError = state.error != null,
                    label = { Text(text = "Folder name", style = StillwaterType.count) },
                    placeholder = { Text(text = "e.g. Research", style = StillwaterType.body) },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { onSubmit() }),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedTextColor = colors.ink,
                        unfocusedTextColor = colors.ink,
                        disabledTextColor = colors.ink2,
                        focusedContainerColor = colors.canvas,
                        unfocusedContainerColor = colors.canvas,
                        disabledContainerColor = colors.canvas,
                        cursorColor = colors.accent,
                        focusedBorderColor = colors.accent,
                        unfocusedBorderColor = colors.lineStrong,
                        disabledBorderColor = colors.line,
                        errorBorderColor = colors.danger,
                        focusedLabelColor = colors.accent,
                        unfocusedLabelColor = colors.ink2,
                        disabledLabelColor = colors.ink3,
                        errorLabelColor = colors.danger,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (state.error != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(text = state.error, style = StillwaterType.count, color = colors.danger)
                }
            }
        },
        confirmButton = {
            Button(
                onClick = onSubmit,
                enabled = !state.busy,
                shape = RoundedCornerShape(999.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = colors.accent,
                    contentColor = colors.onAccent,
                    disabledContainerColor = colors.accent.copy(alpha = 0.6f),
                    disabledContentColor = colors.onAccent,
                ),
                contentPadding = PaddingValues(horizontal = 18.dp, vertical = 8.dp),
            ) {
                if (state.busy) {
                    CircularProgressIndicator(
                        color = colors.onAccent,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(14.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(text = "Saving…", style = StillwaterType.button)
                } else {
                    Text(
                        text = if (state.mode == CollectionDialogMode.Create) "Create" else "Save",
                        style = StillwaterType.button,
                    )
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !state.busy) {
                Text(text = "Cancel", style = StillwaterType.button, color = colors.ink2)
            }
        },
    )
}

@Composable
fun DeleteCollectionDialog(
    target: Collection,
    busy: Boolean,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val colors = Stillwater.colors
    val onDanger = if (colors.isDark) Color(0xFF1B0D0B) else Color.White
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        shape = RoundedCornerShape(22.dp),
        containerColor = colors.surface,
        titleContentColor = colors.ink,
        textContentColor = colors.ink2,
        title = { Text(text = "Delete folder?", style = StillwaterType.section) },
        text = {
            Text(
                text = "Delete “${target.name}”? Subfolders and folder assignments are removed; " +
                    "books stay in your library.",
                style = StillwaterType.body,
            )
        },
        confirmButton = {
            Button(
                onClick = onConfirm,
                enabled = !busy,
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
                Text(text = if (busy) "Deleting…" else "Delete folder", style = StillwaterType.button)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !busy) {
                Text(text = "Cancel", style = StillwaterType.button, color = colors.ink2)
            }
        },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddToCollectionSheet(
    bookTitle: String,
    flatCollections: List<FlatCollection>,
    isMember: (String) -> Boolean,
    busyCollectionId: String?,
    error: String?,
    onToggle: (String) -> Unit,
    onNewFolder: () -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = Stillwater.colors
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.surface,
        contentColor = colors.ink,
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
        dragHandle = {
            Box(
                modifier = Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(width = 38.dp, height = 4.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(colors.lineStrong),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, top = 6.dp, bottom = 24.dp),
        ) {
            Row(verticalAlignment = Alignment.Top) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(text = "Add to collection", style = StillwaterType.section, color = colors.ink)
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = bookTitle,
                        style = StillwaterType.meta,
                        color = colors.ink2,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                GlyphButton(contentDescription = "Close collections", onClick = onDismiss) {
                    CloseGlyph(color = colors.ink2, modifier = Modifier.size(16.dp))
                }
            }
            if (error != null) {
                Spacer(Modifier.height(8.dp))
                Text(text = error, style = StillwaterType.body, color = colors.danger)
            }
            Spacer(Modifier.height(12.dp))
            if (flatCollections.isEmpty()) {
                Text(
                    text = "No folders yet. Create one to group this book.",
                    style = StillwaterType.body,
                    color = colors.ink2,
                )
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (item in flatCollections) {
                        val id = item.collection.id
                        CollectionCheckRow(
                            name = item.collection.name,
                            depth = item.depth,
                            checked = isMember(id),
                            busy = busyCollectionId == id,
                            enabled = busyCollectionId == null,
                            onToggle = { onToggle(id) },
                        )
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            SheetAction(
                label = "New folder",
                onClick = onNewFolder,
                glyph = { color, modifier -> FolderGlyph(color = color, modifier = modifier) },
            )
        }
    }
}

@Composable
private fun CollectionCheckRow(
    name: String,
    depth: Int,
    checked: Boolean,
    busy: Boolean,
    enabled: Boolean,
    onToggle: () -> Unit,
) {
    val colors = Stillwater.colors
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = (minOf(depth, 4) * 16).dp)
            .clip(shape)
            .background(if (checked) colors.accentSoft else colors.surface)
            .border(1.dp, if (checked) colors.accent.copy(alpha = 0.45f) else colors.line, shape)
            .toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Checkbox,
                onValueChange = { onToggle() },
            )
            .heightIn(min = 48.dp)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = colors.accent,
                strokeWidth = 2.dp,
                modifier = Modifier.size(18.dp),
            )
        } else {
            SelectBadge(checked = checked, size = 22.dp)
        }
        Spacer(Modifier.width(10.dp))
        FolderGlyph(color = if (checked) colors.accent else colors.ink2, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Text(
            text = name,
            style = StillwaterType.button,
            color = colors.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
