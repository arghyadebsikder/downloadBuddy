package com.downloadbuddy.android

import android.content.ContentValues
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.documentfile.provider.DocumentFile
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.io.File
import java.io.InputStream
import java.io.OutputStream

fun mimeOf(name: String): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(PublishPaths.extension(name)) ?: "application/octet-stream"

/**
 * Moves finished files out of the app's folder into Downloads/DownloadBuddy (Android 10+) or the
 * folder the user chose, and tells the engine where they went. On Android 8 and 9 without a chosen
 * folder they stay where they are and are shared from there.
 */
class Publisher(private val app: BuddyApp) {
    private val one = Mutex()
    private val queued = HashMap<String, Deferred<Boolean>>()

    /**
     * `justFinished`: not a retry after a restart, so it's worth announcing even without a move.
     * The result is false when the files couldn't be saved.
     */
    fun publish(id: String, justFinished: Boolean): Deferred<Boolean> = synchronized(queued) {
        queued.getOrPut(id) { start(id, justFinished) }
    }

    private fun start(id: String, justFinished: Boolean) =
        app.scope.async(Dispatchers.IO) {
            one.withLock {
                val d = app.repo.get(id)
                try {
                    if (d != null && d.location == null) move(d, justFinished)
                    true
                } catch (e: Exception) {
                    Log.w("buddy", "couldn't save $id", e)
                    app.repo.publishing.update { it - id } // first, as in move()
                    app.repo.get(id)?.let { app.notifications.saveFailed(it) }
                    app.repo.notice(app.getString(R.string.save_failed))
                    false
                } finally {
                    app.repo.publishing.update { it - id }
                    synchronized(queued) { queued.remove(id) }
                    app.repo.refresh()
                }
            }
        }

    /** `label`: the name shown on the details screen. */
    private class Item(val file: File, val folders: List<String>, val label: String = file.name)

    private fun files(d: Download): List<Item> {
        val root = File(d.dir, d.fileName)
        val base = PublishPaths.segments(app.downloadDir.path, d.dir)
        if (d.fileName.isEmpty() || !root.exists()) return emptyList()
        if (root.isDirectory) {
            val picked = app.prefs.picked(d.id)
            // A torrent of one file needs no folder of its own.
            root.listFiles()?.singleOrNull()?.takeIf { it.isFile }?.let { return listOf(Item(it, base)) }
            return PublishPaths.picked(root, picked)
                .map {
                    val inside = it.parentFile!!.relativeTo(root).invariantSeparatorsPath
                    val label = it.relativeTo(root).invariantSeparatorsPath
                    Item(it, base + d.fileName + inside.split('/').filter { s -> s.isNotEmpty() }, label)
                }.toList()
        }
        val sidecars = if (d.kind != "media") emptyList() else {
            File(d.dir).listFiles().orEmpty().filter { PublishPaths.isSidecar(d.fileName, it.name) }
        }
        return (listOf(root) + sidecars).map { Item(it, base) }
    }

    private fun move(d: Download, justFinished: Boolean) {
        val folder = (app.prefs.dest(d.id) ?: app.prefs.folder)?.takeIf { it.isNotEmpty() }
        // Empty once the files have been moved.
        val items = files(d)
        if (items.isEmpty()) {
            if (justFinished) app.notifications.cancel(d.id)
            return
        }
        // A torrent that was seeding was announced when it finished.
        val announce = d.kind != "torrent" || !app.notifications.isShowing(d.id + "done")
        if (folder == null && Build.VERSION.SDK_INT < 29) {
            if (announce && justFinished) app.notifications.finished(d)
            return
        }
        val total = items.sumOf { it.file.length() }.coerceAtLeast(1)
        var copied = 0L
        var shown = 0L
        val progress = { n: Int ->
            copied += n
            val now = System.currentTimeMillis()
            if (now - shown > 700) {
                shown = now
                val f = copied.toFloat() / total
                app.repo.publishing.update { it + (d.id to f) }
                app.notifications.saving(d)
            }
        }
        app.repo.publishing.update { it + (d.id to 0f) }
        Transfers.ensure(app)
        val saved = mutableListOf<Saved>()
        try {
            for (item in items) {
                val name = item.file.name
                val uri = item.file.inputStream().use { input ->
                    when {
                        folder != null -> toFolder(Uri.parse(folder), item.folders, name, input, progress)
                        Build.VERSION.SDK_INT >= 29 -> toDownloads(item.folders, name, input, progress)
                        else -> error("no folder")
                    }
                }
                saved += Saved(item.label, uri.toString())
            }
        } catch (e: Exception) {
            saved.forEach { deleteUri(app, Uri.parse(it.uri)) }
            throw e
        }
        app.prefs.setSaved(d.id, saved)
        val location = saved.first().uri
        app.act { it.setLocation(d.id, location) }
        items.forEach { it.file.delete() }
        val root = File(d.dir, d.fileName)
        if (root.isDirectory) root.deleteRecursively()
        // No longer moving before what follows is posted, or the service's notification could
        // still stand for it and take "Downloaded" down as its own.
        app.repo.publishing.update { it - d.id }
        app.notifications.cancel(d.id)
        if (announce) app.notifications.finished(d.copy(location = location, seeding = null))
    }

    private fun copy(input: InputStream, output: OutputStream, progress: (Int) -> Unit) {
        val buffer = ByteArray(256 * 1024)
        while (true) {
            val n = input.read(buffer)
            if (n < 0) return
            output.write(buffer, 0, n)
            progress(n)
        }
    }

    @RequiresApi(29)
    private fun toDownloads(folders: List<String>, name: String, input: InputStream, progress: (Int) -> Unit): Uri {
        val resolver = app.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, mimeOf(name))
            put(MediaStore.Downloads.RELATIVE_PATH, PublishPaths.mediaStorePath(folders))
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        // A taken name gets " (1)" added by Android.
        val uri = resolver.insert(MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values)!!
        try {
            resolver.openOutputStream(uri)!!.use { copy(input, it, progress) }
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
        resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
        return uri
    }

    private fun toFolder(tree: Uri, folders: List<String>, name: String, input: InputStream, progress: (Int) -> Unit): Uri {
        var dir = DocumentFile.fromTreeUri(app, tree)!!
        for (f in folders) dir = dir.findFile(f)?.takeIf { it.isDirectory } ?: dir.createDirectory(f)!!
        val file = dir.createFile(mimeOf(name), name)!!
        try {
            app.contentResolver.openOutputStream(file.uri)!!.use { copy(input, it, progress) }
        } catch (e: Exception) {
            file.delete()
            throw e
        }
        return file.uri
    }
}
