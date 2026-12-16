package com.downloadbuddy.android

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File

/** The finished file: where it was published, else still in the app's folder. */
fun fileUri(context: Context, d: Download): Uri? {
    d.location?.let { return Uri.parse(it) }
    if (d.fileName.isEmpty()) return null
    var file = File(d.dir, d.fileName)
    // A torrent that is still seeding is a folder here: open the largest of the picked files.
    if (file.isDirectory) {
        val picked = (context.applicationContext as BuddyApp).prefs.picked(d.id)
        file = PublishPaths.picked(file, picked).maxByOrNull { it.length() } ?: return null
    }
    if (!file.isFile) return null
    return runCatching { FileProvider.getUriForFile(context, "${context.packageName}.files", file) }.getOrNull()
}

fun openIntent(context: Context, uri: Uri, name: String): Intent =
    Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, context.contentResolver.getType(uri) ?: mimeOf(name))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)

fun shareIntent(context: Context, uris: List<Uri>, name: String): Intent {
    val send = Intent(if (uris.size > 1) Intent.ACTION_SEND_MULTIPLE else Intent.ACTION_SEND)
        .setType(if (uris.size > 1) "*/*" else context.contentResolver.getType(uris[0]) ?: mimeOf(name))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    if (uris.size > 1) {
        send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
    } else {
        send.putExtra(Intent.EXTRA_STREAM, uris[0])
    }
    send.clipData = ClipData.newRawUri(name, uris[0]).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
    return Intent.createChooser(send, name).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
}

fun deleteUri(context: Context, uri: Uri) {
    runCatching {
        if (uri.authority == MediaStore.AUTHORITY) context.contentResolver.delete(uri, null, null)
        else DocumentsContract.deleteDocument(context.contentResolver, uri)
    }.onFailure { Log.w("buddy", "couldn't delete $uri", it) }
}

/** "Delete file" for a published download (the engine deletes what is still in the app's folder). */
fun deletePublished(app: BuddyApp, d: Download) {
    val uris = app.prefs.saved(d.id).map { it.uri }.ifEmpty { listOfNotNull(d.location) }
    uris.filter { it.startsWith("content:") }.forEach { deleteUri(app, Uri.parse(it)) }
}
