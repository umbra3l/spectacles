package com.umbra3l.spectacles.nativeapp

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.io.FileOutputStream
import java.util.UUID

// Document-picker filters; markdown books usually report text types or octet-stream.
val BOOK_IMPORT_MIME_TYPES = arrayOf(
    "application/pdf",
    "application/epub+zip",
    "text/plain",
    "text/markdown",
    "text/*",
    "application/octet-stream",
)

/**
 * Copies a document-picker URI into the app's persistent `books/` folder, using the
 * core's `<books>/<uuid>/<name>` layout so owned copies can be cleaned up later.
 */
fun copyPickedBook(context: Context, uri: Uri): String {
    val appContext = context.applicationContext
    val displayName = queryDisplayName(appContext, uri) ?: "book"
    val name = displayName.substringAfterLast('/').substringAfterLast('\\')
    val extension = name.substringAfterLast('.', "")
        .takeIf { it.isNotEmpty() && it.length <= 8 && it.all(Char::isLetterOrDigit) }
    val stem = name.substringBeforeLast('.', name)
        .map { if (it.isLetterOrDigit() || it in "._- ") it else '_' }
        .joinToString("")
        .trim()
        .trimStart('.')
        .trim()
        .take(80)
        .trim()
        .ifBlank { "book" }
    val safeName = if (extension != null) "$stem.$extension" else stem

    val folder = File(File(appContext.dataDir, "books"), UUID.randomUUID().toString())
    if (!folder.exists() && !folder.mkdirs()) {
        throw IllegalStateException("Could not create the book storage folder.")
    }
    val target = File(folder, safeName)
    val input = appContext.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("Could not open the selected file.")
    input.use { stream ->
        FileOutputStream(target).use { output -> stream.copyTo(output) }
    }
    return target.absolutePath
}

private fun queryDisplayName(context: Context, uri: Uri): String? {
    try {
        context.contentResolver
            .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) {
                        val value = cursor.getString(index)
                        if (!value.isNullOrBlank()) return value
                    }
                }
            }
    } catch (_: Exception) {
        // Fall back to the URI path below.
    }
    return uri.lastPathSegment?.substringAfterLast('/')?.substringAfterLast(':')
}
