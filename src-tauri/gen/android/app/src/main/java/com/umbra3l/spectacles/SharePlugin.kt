package com.umbra3l.spectacles

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class ShareFilesArgs {
  lateinit var paths: Array<String>
}

/**
 * Hands already-downloaded book files to the Android share sheet (mail, chat apps, ...)
 * through the app's non-exported FileProvider with per-intent read grants.
 */
@TauriPlugin
class SharePlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun shareFiles(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ShareFilesArgs::class.java)
      val files = args.paths.map { File(it) }.filter { it.isFile }
      if (files.isEmpty()) {
        invoke.reject("No shareable files were found")
        return
      }

      val authority = "${activity.packageName}.fileprovider"
      val uris = files.map { FileProvider.getUriForFile(activity, authority, it) }
      val clip = ClipData.newUri(activity.contentResolver, "Spectacles", uris.first())
      for (uri in uris.drop(1)) {
        clip.addItem(ClipData.Item(uri))
      }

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
      activity.startActivity(chooser)

      val result = JSObject()
      result.put("count", uris.size)
      invoke.resolve(result)
    } catch (ex: ActivityNotFoundException) {
      invoke.reject("No app available to receive shared files")
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "Failed to share the selected books")
    }
  }
}
