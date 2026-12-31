package com.downloadbuddy.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.LinkKind
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Request
import com.downloadbuddy.android.Transfers
import com.downloadbuddy.android.ffi.FfiException
import com.downloadbuddy.android.linkKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

fun headersJson(headers: List<Pair<String, String>>): String =
    if (headers.isEmpty()) "" else JSONArray(headers.map { JSONArray(listOf(it.first, it.second)) }).toString()

/** An AddRequest for a plain file. */
fun addJson(
    url: String,
    headers: List<Pair<String, String>>,
    source: String?,
    fileName: String? = null,
    checksum: String? = null,
    start: Boolean = true,
): String = JSONObject()
    .put("url", url)
    .put("start", start)
    .put("fileName", fileName?.ifBlank { null } ?: JSONObject.NULL)
    .put("checksum", checksum?.ifBlank { null } ?: JSONObject.NULL)
    .put("source", source ?: JSONObject.NULL)
    .put("headers", JSONArray(headers.map { JSONArray(listOf(it.first, it.second)) }))
    .toString()

/** Records the folder and Wi-Fi choices for new downloads and starts the background work. */
fun started(app: BuddyApp, ids: List<String>, dest: String?, wifiOnly: Boolean) {
    if (dest != null) ids.forEach { app.prefs.setDest(it, dest) }
    if (wifiOnly) {
        app.prefs.wifiIds = app.prefs.wifiIds + ids
        if (!app.constraints.unmetered) app.prefs.autoPaused = app.prefs.autoPaused + ids
        app.scope.launch { app.constraints.applyWifiOnly() }
    }
    Transfers.ensure(app)
}

/**
 * Scrolling content with the folder and the main button staying in view under it. Its height is
 * fixed: a sheet that grows when the file list or the video's formats arrive can be left partly off
 * the screen. `title` names the sheet; a video's sheet starts with its picture instead of showing it.
 */
@Composable
fun SheetBody(
    title: String,
    footer: @Composable ColumnScope.() -> Unit,
    showTitle: Boolean = true,
    content: LazyListScope.() -> Unit,
) {
    Column(
        Modifier.fillMaxWidth().fillMaxHeight(0.93f).imePadding().padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
            .semantics { paneTitle = title },
    ) {
        if (showTitle) {
            Text(
                title,
                Modifier.padding(bottom = 14.dp).semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        val list = rememberLazyListState()
        LazyColumn(Modifier.weight(1f), state = list, content = content)
        // A list that happens to end on a whole row looks complete: the line says there is more.
        if (list.canScrollForward) HorizontalDivider(color = palette.line)
        Column(Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = footer)
    }
}

/** One part of a sheet, with the design's gap under it. */
fun LazyListScope.block(content: @Composable () -> Unit) = item { Box(Modifier.padding(bottom = 14.dp)) { content() } }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SheetHost(request: Request, onSwitch: (Request) -> Unit, onClose: () -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        containerColor = palette.bg,
        contentColor = palette.ink,
        scrimColor = palette.scrim,
        dragHandle = { Box(Modifier.padding(top = 12.dp, bottom = 14.dp).size(36.dp, 4.dp).clip(CircleShape).background(palette.line)) },
    ) {
        // A different request gets a fresh sheet.
        key(request.javaClass, (request as? Request.Refresh)?.id, (request as? Request.Torrent)) {
            when (request) {
                is Request.Link -> LinkSheet(request, onTorrent = onSwitch, onClose = onClose)
                is Request.Torrent -> TorrentSheet(
                    request,
                    onClose,
                    onChange = { onSwitch(Request.Link()) }.takeIf { request.changeable },
                )
                is Request.Links -> LinksSheet(request, onClose)
                is Request.Refresh -> RefreshSheet(request.id, onClose)
            }
        }
    }
}

/** Pick which links of a page to download. */
@Composable
private fun LinksSheet(request: Request.Links, onClose: () -> Unit) {
    val app = rememberApp()
    val scope = rememberCoroutineScope()
    val gate = rememberStartGate()
    var picked by remember { mutableStateOf(emptySet<Int>()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var dest by remember { mutableStateOf<String?>(null) }

    fun download() = gate {
        busy = true
        val chosen = picked.sorted()
        val folder = dest
        // On the app's scope: closing the sheet part way through must not lose the folder for those added.
        val adding = app.scope.async(Dispatchers.Main) {
            val ids = mutableListOf<String>()
            var failed: String? = null
            app.io { engine ->
                for (i in chosen) {
                    val (url, _) = request.links[i]
                    try {
                        ids += engine.add(addJson(url, request.headers, request.source))
                    } catch (e: FfiException.Failed) {
                        failed = e.detail
                    }
                }
            }
            started(app, ids, folder, false)
            failed
        }
        scope.launch {
            val failed = adding.await()
            if (failed == null) onClose() else {
                error = failed
                busy = false
            }
        }
    }

    SheetBody(
        stringResource(R.string.links_title),
        footer = {
            error?.let { Note(it, palette.red) }
            FolderRow(dest) { dest = it }
            PrimaryButton(
                if (busy) stringResource(R.string.adding)
                else pluralStringResource(R.plurals.download_links, picked.size, picked.size),
                ::download,
                Modifier.fillMaxWidth(),
                enabled = picked.isNotEmpty(),
                big = true,
                busy = busy,
            )
        },
    ) {
        item {
            CheckRow(picked.size == request.links.size, stringResource(R.string.select_all), {
                picked = if (picked.size == request.links.size) emptySet() else request.links.indices.toSet()
            })
        }
        items(request.links.size) { i ->
            val (url, text) = request.links[i]
            val name = url.substringBefore('?').trimEnd('/').substringAfterLast('/')
            val label = name.ifBlank { text.ifBlank { url } }
            CheckRow(
                i in picked,
                label,
                { picked = if (i in picked) picked - i else picked + i },
                detail = text.takeIf { it.isNotBlank() && it != label },
            )
        }
    }
}

/** Gives an expired download a fresh link, after checking it is the same file. */
@Composable
private fun RefreshSheet(id: String, onClose: () -> Unit) {
    val app = rememberApp()
    val scope = rememberCoroutineScope()
    var url by remember { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    var mismatch by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    fun run(force: Boolean) {
        checking = true
        error = null
        scope.launch {
            try {
                Transfers.ensure(app)
                val result = JSONObject(app.io { it.refreshLink(id, url.trim(), "", force) })
                if (result.getString("result") == "accepted") onClose() else mismatch = result.getString("reason")
            } catch (e: FfiException.Failed) {
                error = e.detail
            }
            checking = false
        }
    }

    SheetBody(
        stringResource(R.string.refresh_link),
        footer = {
            if (mismatch != null) {
                QuietButton(
                    stringResource(R.string.restart_with_link),
                    { run(true) },
                    Modifier.fillMaxWidth(),
                    color = palette.red,
                )
            }
            PrimaryButton(
                stringResource(R.string.check_continue),
                { run(false) },
                Modifier.fillMaxWidth(),
                enabled = linkKind(url) != LinkKind.NONE && !checking,
                big = true,
            )
        },
    ) {
        block { Text(stringResource(R.string.refresh_intro), color = palette.soft) }
        block {
            Field(url, { url = it; mismatch = null; error = null }, stringResource(R.string.new_link), singleLine = false)
        }
        if (checking) block { Busy(stringResource(R.string.refresh_checking)) }
        mismatch?.let { block { Text(it, color = palette.amber) } }
        error?.let { block { Text(it, color = palette.red) } }
    }
}
