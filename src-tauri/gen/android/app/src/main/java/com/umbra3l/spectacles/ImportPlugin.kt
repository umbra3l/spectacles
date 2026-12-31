package com.umbra3l.spectacles

import android.app.Activity
import android.net.Uri
import android.provider.OpenableColumns
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileOutputStream
import java.util.UUID

@InvokeArg
class CopyPickedFileArgs {
  lateinit var uri: String
  lateinit var destinationDir: String
}

/**
 * Copies a document-picker content:// URI into the app's own storage, keeping the
 * original display name (so titles and format detection work) under a unique folder.
 */
@TauriPlugin
class ImportPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun copyPickedFile(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(CopyPickedFileArgs::class.java)
      val uri = Uri.parse(args.uri)
      val displayName = queryDisplayName(uri) ?: "book"
      val extension = displayName
        .substringAfterLast('.', "")
        .takeIf { it.isNotEmpty() && it.length <= 8 && it.all { ch -> ch.isLetterOrDigit() } }
      val stem = displayName
        .substringBeforeLast('.', displayName)
        .replace(Regex("[^A-Za-z0-9._-]"), "_")
        .take(80)
        .ifBlank { "book" }
      val safeName = if (extension != null) "$stem.$extension" else stem

      val folder = File(args.destinationDir, UUID.randomUUID().toString())
      if (!folder.exists() && !folder.mkdirs()) {
        throw IllegalStateException("Could not create the book storage folder")
      }
      val target = File(folder, safeName)
      val input = activity.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("Could not open the selected file")
      input.use { stream ->
        FileOutputStream(target).use { output -> stream.copyTo(output) }
      }

      val result = JSObject()
      result.put("path", target.absolutePath)
      result.put("name", displayName)
      invoke.resolve(result)
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "Failed to copy the selected file")
    }
  }

  private fun queryDisplayName(uri: Uri): String? {
    try {
      activity.contentResolver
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
      // fall back to the URI path below
    }
    return uri.lastPathSegment?.substringAfterLast('/')?.substringAfterLast(':')
  }
}
