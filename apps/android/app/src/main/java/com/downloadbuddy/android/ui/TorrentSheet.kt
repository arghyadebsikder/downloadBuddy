package com.downloadbuddy.android.ui

import android.os.StatFs
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.LinkKind
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Request
import com.downloadbuddy.android.ffi.FfiException
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.linkKind
import com.downloadbuddy.android.objects
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL

private const val MAX_TORRENT = 10 * 1024 * 1024

private fun InputStream.readTorrent(): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(64 * 1024)
    while (true) {
        val n = read(buffer)
        if (n < 0) return out.toByteArray()
        out.write(buffer, 0, n)
        if (out.size() > MAX_TORRENT) throw IOException("That file is too large to be a torrent.")
    }
}

/** A .torrent file from the web, or the magnet link its address turns into. */
private fun fetch(url: String, headers: List<Pair<String, String>>): Pair<ByteArray?, String?> {
    var at = URL(url)
    var sent = headers
    repeat(6) {
        val c = at.openConnection() as HttpURLConnection
        c.instanceFollowRedirects = false
        c.connectTimeout = 30_000
        c.readTimeout = 30_000
        sent.forEach { (k, v) -> c.setRequestProperty(k, v) }
        try {
            val code = c.responseCode
            if (code in 300..399) {
                val to = c.getHeaderField("Location") ?: throw IOException("The link leads nowhere.")
                if (linkKind(to) == LinkKind.MAGNET) return null to to
                val next = URL(at, to)
                // Another site doesn't get this one's cookies.
                if (next.host != at.host) sent = sent.filterNot { it.first.equals("Cookie", ignoreCase = true) }
                at = next
            } else if (code != 200) {
                throw IOException("The server returned an error ($code).")
            } else {
                return c.inputStream.use { it.readTorrent() } to null
            }
        } finally {
            c.disconnect()
        }
    }
    throw IOException("Too many redirects.")
}

private suspend fun info(app: BuddyApp, request: Request.Torrent): JSONObject {
    var magnet = request.url?.takeIf { linkKind(it) == LinkKind.MAGNET }
    var bytes: ByteArray? = null
    if (magnet == null) {
        withContext(Dispatchers.IO) {
            val file = request.file
            if (file != null) {
                bytes = app.contentResolver.openInputStream(file)!!.use { it.readTorrent() }
            } else {
                val got = fetch(request.url!!, request.headers)
                bytes = got.first
                magnet = got.second
            }
        }
    }
    return JSONObject(app.io { e -> magnet?.let { e.torrentInfoMagnet(it) } ?: e.torrentInfoFile(bytes!!) })
}

/** Pick which files of a torrent to download. */
@Composable
fun TorrentSheet(request: Request.Torrent, onClose: () -> Unit, onChange: (() -> Unit)? = null) {
    val app = rememberApp()
    val scope = rememberCoroutineScope()
    val gate = rememberStartGate()
    var info by remember { mutableStateOf<JSONObject?>(null) }
    var picked by remember { mutableStateOf(emptySet<Int>()) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var dest by remember { mutableStateOf<String?>(null) }
    var wifi by remember { mutableStateOf(false) }

    LaunchedEffect(request) {
        error = null
        try {
            val found = info(app, request)
            picked = found.getJSONArray("files").objects().map { it.getInt("index") }.toSet()
            info = found
        } catch (e: FfiException.Failed) {
            error = e.detail
        } catch (e: IOException) {
            error = e.message
        } catch (e: SecurityException) {
            error = e.message
        }
    }

    val files = remember(info) { info?.getJSONArray("files")?.objects().orEmpty() }
    val size = files.filter { it.getInt("index") in picked }.sumOf { it.getLong("size") }
    val free = remember(info) { StatFs(app.downloadDir.apply { mkdirs() }.path).availableBytes }

    fun startTorrent() = gate {
        val found = info!!
        busy = true
        error = null
        val all = picked.size == files.size
        val chosen = if (all) null else picked.sorted().map { it.toUInt() }
        val paths = files.filter { it.getInt("index") in picked }.map { it.getString("path") }.toSet()
        val folder = dest
        val wifiOnly = wifi
        // On the app's scope, as for a link: closing the sheet meanwhile must lose none of this.
        val adding = app.scope.async(Dispatchers.Main) {
            val id = app.io { it.addTorrent(found.toString(), chosen, null) }
            if (!all) app.prefs.setPicked(id, paths)
            started(app, listOf(id), folder, wifiOnly)
        }
        scope.launch {
            try {
                adding.await()
                onClose()
            } catch (e: FfiException.Failed) {
                error = e.detail
                busy = false
            }
        }
    }

    SheetBody(
        stringResource(R.string.torrent_title),
        footer = {
            error?.let { Note(it, palette.red) }
            if (info != null) FolderRow(dest) { dest = it }
            PrimaryButton(
                stringResource(if (busy) R.string.adding else R.string.start_torrent),
                ::startTorrent,
                Modifier.fillMaxWidth(),
                enabled = info != null && picked.isNotEmpty(),
                big = true,
                busy = busy,
            )
        },
    ) {
        val found = info
        if (found == null) {
            if (error == null) block { Busy(stringResource(R.string.torrent_loading)) }
        } else {
            block {
                Panel {
                    Text(
                        found.getString("name"),
                        Modifier.padding(top = 6.dp),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Note(stringResource(R.string.torrent_selected, picked.size, files.size, formatSize(size)))
                    Note(
                        stringResource(R.string.free_space, formatSize(free)),
                        if (size > free) palette.red else palette.soft,
                        Modifier.padding(bottom = 6.dp),
                    )
                }
            }
            item {
                CheckRow(picked.size == files.size, stringResource(R.string.select_all), {
                    picked = if (picked.size == files.size) emptySet() else files.map { it.getInt("index") }.toSet()
                })
            }
            items(files.size) { i ->
                val f = files[i]
                val index = f.getInt("index")
                CheckRow(
                    index in picked,
                    f.getString("path"),
                    { picked = if (index in picked) picked - index else picked + index },
                    trailing = formatSize(f.getLong("size")),
                )
            }
            block { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }, Modifier.padding(top = 8.dp)) }
        }
        if (onChange != null) block { TextLink(stringResource(R.string.change_link), onChange) }
    }
}
