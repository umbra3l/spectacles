package com.umbra3l.spectacles.nativeapp

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import com.umbra3l.spectacles.core.Book
import java.io.File

/**
 * Hands downloaded book files to the Android share sheet through the app's
 * non-exported FileProvider with per-intent read grants. Returns an error
 * message for a snackbar, or null when the chooser opened.
 */
fun shareBooks(context: Context, books: List<Book>): String? {
    val files = books
        .filter { it.downloaded }
        .map { File(it.path) }
        .filter { it.isFile }
    if (files.isEmpty()) return "No shareable files were found."
    return try {
        val authority = "${context.packageName}.fileprovider"
        val uris = files.map { FileProvider.getUriForFile(context, authority, it) }
        val clip = ClipData.newUri(context.contentResolver, "Spectacles", uris.first())
        for (uri in uris.drop(1)) clip.addItem(ClipData.Item(uri))

        val send = if (uris.size == 1) {
            Intent(Intent.ACTION_SEND)
                .setType("*/*")
                .putExtra(Intent.EXTRA_STREAM, uris.first())
        } else {
            Intent(Intent.ACTION_SEND_MULTIPLE)
                .setType("*/*")
                .putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        }
        send.clipData = clip
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val chooser = Intent.createChooser(send, "Share books")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        chooser.clipData = clip
        if (context !is Activity) chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(chooser)
        null
    } catch (e: ActivityNotFoundException) {
        "No app available to receive shared files."
    } catch (e: Exception) {
        "Could not share: ${e.message ?: "try again."}"
    }
}
