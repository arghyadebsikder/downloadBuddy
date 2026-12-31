package com.downloadbuddy.android.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.progressSemantics
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.downloadbuddy.android.Download
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Saved
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.formatSpeed
import com.downloadbuddy.android.hasTrack
import com.downloadbuddy.android.moveTarget
import com.downloadbuddy.android.objects
import com.downloadbuddy.android.openIntent
import com.downloadbuddy.android.percent
import com.downloadbuddy.android.trackFraction
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.util.Date
import java.util.Locale

@Composable
fun DetailsScreen(id: String, onBack: () -> Unit, onRefresh: (String) -> Unit) {
    val app = rememberApp()
    val items by app.repo.items.collectAsStateWithLifecycle()
    val loaded by app.repo.loaded.collectAsStateWithLifecycle()
    val hidden by app.repo.hidden.collectAsStateWithLifecycle()
    val publishing by app.repo.publishing.collectAsStateWithLifecycle()
    val download = items.firstOrNull { it.id == id }
    var details by remember { mutableStateOf<JSONObject?>(null) }
    var deleting by remember { mutableStateOf(false) }
    var deletingFiles by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val message: (String) -> Unit = { scope.launch { snackbar.showSnackbar(it) } }
    val actions = rememberActions({}, message)
    val queue = items.filter { !it.done && it.id !in hidden }.map { it.id }

    // The log, checksums and addresses aren't part of the events.
    LaunchedEffect(id) {
        while (true) {
            details = app.io { it.details(id) }?.let { JSONObject(it) }
            delay(1500)
        }
    }
    // Removed from somewhere else (a notification, the browser).
    LaunchedEffect(loaded, items) { if (loaded && app.repo.get(id) == null) onBack() }
    LaunchedEffect(Unit) { app.repo.notices.collect { snackbar.showSnackbar(it) } }

    Scaffold(
        containerColor = palette.bg,
        topBar = { ScreenBar("", onBack) },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val d = download ?: return@Scaffold
        LazyColumn(
            Modifier.padding(padding).fillMaxSize().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            item {
                Text(
                    d.name,
                    Modifier.semantics { heading() },
                    style = MaterialTheme.typography.headlineSmall,
                    maxLines = 4,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            item { Progress(d, publishing[d.id]) }
            item {
                Buttons(
                    d,
                    actions,
                    canMoveUp = !d.done && moveTarget(queue, d.id, true) != null,
                    canMoveDown = !d.done && moveTarget(queue, d.id, false) != null,
                    onMove = { up -> app.move(d.id, up) },
                    onRefresh = { onRefresh(d.id) },
                    onRemove = { deletingFiles = false; deleting = true },
                    onDelete = { deletingFiles = true; deleting = true },
                )
            }
            item { Facts(d) }
            item { LinkFact(d.url, message) }
            val more = details
            if (more != null) {
                if (!more.isNull("checksumExpected") || !more.isNull("checksumActual")) item { Checksums(more) }
                val saved = app.prefs.saved(d.id)
                if (saved.size > 1) {
                    item { SectionHeading(stringResource(R.string.files), Modifier.padding(start = 16.dp)) }
                    items(saved.size) { SavedFile(saved[it], message) }
                }
                val log = more.getJSONArray("log").objects()
                if (log.isNotEmpty()) {
                    item { SectionHeading(stringResource(R.string.log), Modifier.padding(start = 16.dp, top = 8.dp)) }
                    items(log.size) { i ->
                        val line = log[i]
                        val time = DateFormat.getTimeFormat(app).format(Date(line.getLong("ts") * 1000))
                        Note("$time  ${line.getString("message")}", modifier = Modifier.padding(horizontal = 16.dp))
                    }
                }
            }
        }
    }

    if (deleting) {
        DeleteDialog(1, onDismiss = { deleting = false }, deleteFiles = deletingFiles) { files ->
            app.repo.remove(listOf(id), files)
            onBack()
        }
    }
}

/** The row's progress bar again, large. Nothing to fill: just the words. */
@Composable
private fun Progress(d: Download, saving: Float?) {
    val context = LocalContext.current
    val words = rowText(context, d, saving, false)
    if (!d.hasTrack(saving)) {
        Text(words, color = toneOf(d))
        return
    }
    val fraction = d.trackFraction(saving)
    val shown = if (saving != null) (saving * 100).toInt() else percent(d.downloaded, d.size)
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.mist)
            .progressFill(fraction, paused = d.state == "paused" && saving == null)
            .then(if (fraction != null) Modifier.progressSemantics(fraction) else Modifier.progressSemantics())
            .padding(horizontal = 16.dp, vertical = 16.dp),
    ) {
        Text(shown?.let { "$it%" } ?: formatSize(d.downloaded), style = MaterialTheme.typography.displaySmall)
        // The percentage is already there, large, and the sizes are listed below.
        val rest = words.removePrefix("$shown%, ").substringBefore(", $shown% of ")
        if (rest != "$shown%") Text(rest, Modifier.padding(top = 4.dp), color = toneOf(d))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Buttons(
    d: Download,
    actions: Actions,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onMove: (up: Boolean) -> Unit,
    onRefresh: () -> Unit,
    onRemove: () -> Unit,
    onDelete: () -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val canRefresh = d.kind == "http" && d.state in listOf("linkExpired", "failed", "paused", "waiting")
    // The one thing most likely wanted now.
    val main: Pair<Int, () -> Unit>? = when {
        d.done -> R.string.open to { actions.open(d) }
        d.state == "linkExpired" -> R.string.refresh_link to onRefresh
        d.state == "paused" -> R.string.resume to { actions.resume(d.id) }
        d.state == "failed" -> R.string.retry to { actions.resume(d.id) }
        d.state == "queued" -> R.string.start_now to { actions.startNow(d.id) }
        d.state == "waiting" && !d.held -> R.string.retry_now to { actions.resume(d.id) }
        d.live && d.running -> R.string.stop_recording to { actions.stopRecording(d.id) }
        else -> R.string.pause to { actions.pause(d.id) }
    }
    main?.let { (label, run) -> PrimaryButton(stringResource(label), run, Modifier.fillMaxWidth()) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        @Composable
        fun button(label: Int, run: () -> Unit) = QuietButton(stringResource(label), run)
        if (d.done) button(R.string.share) { actions.share(d) }
        // Pause stays at hand whenever it isn't the main button (waiting for Wi-Fi or power, it is).
        if (!d.done && (d.state == "queued" || (d.state == "waiting" && !d.held) || (d.live && d.running))) {
            button(R.string.pause) { actions.pause(d.id) }
        }
        if (d.seeding != null) button(R.string.stop_seeding) { actions.stopSeeding(d.id) }
        if (canRefresh && d.state != "linkExpired") button(R.string.refresh_link, onRefresh)
        if (canMoveUp) button(R.string.move_up) { onMove(true) }
        if (canMoveDown) button(R.string.move_down) { onMove(false) }
    }
    FlowRow {
        TextLink(stringResource(R.string.remove), onRemove, color = palette.red)
        if (d.done) TextLink(stringResource(R.string.delete_file), onDelete, color = palette.red)
    }
}

@Composable
private fun Fact(label: String, value: String) = Column(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
    Note(label)
    SelectionContainer { Text(value) }
}

@Composable
private fun Facts(d: Download) {
    val app = rememberApp()
    val unknown = stringResource(R.string.unknown)
    Panel {
        d.errorMessage?.let { Fact(stringResource(R.string.problem), it) }
        val size = d.size?.let { formatSize(it) } ?: unknown
        Fact(
            stringResource(R.string.size),
            if (d.done) size else stringResource(R.string.size_of, formatSize(d.downloaded), size),
        )
        if (d.running) {
            Fact(stringResource(R.string.speed), formatSpeed(d.speed))
            if (d.kind == "http") Fact(stringResource(R.string.connections), d.connections.toString())
            if (!d.resumable && d.kind == "http" && d.state == "downloading") {
                Fact(stringResource(R.string.resume), stringResource(R.string.not_resumable))
            }
        }
        if (d.kind == "torrent") {
            // While downloading the engine reports peers as the stage.
            val peers = d.seeding?.peers?.toString() ?: d.stage?.takeIf { it.endsWith("peers") }?.substringBefore(' ')
            peers?.let { Fact(stringResource(R.string.peers), it) }
            d.seeding?.let {
                Fact(stringResource(R.string.ratio), String.format(Locale.US, "%.2f", it.ratio))
                Fact(
                    stringResource(R.string.uploaded),
                    stringResource(R.string.uploaded_value, formatSize(it.uploaded), formatSpeed(it.upSpeed)),
                )
            }
        }
        val folder = app.prefs.saved(d.id).isNotEmpty() || d.location != null
        Fact(
            stringResource(R.string.saved_in),
            if (!folder) stringResource(R.string.in_app_folder) else {
                (app.prefs.dest(d.id) ?: app.prefs.folder)?.takeIf { it.isNotEmpty() }
                    ?.let { folderName(app, it) } ?: "Downloads/DownloadBuddy"
            },
        )
    }
}

@Composable
private fun LinkFact(url: String, message: (String) -> Unit) {
    val context = LocalContext.current
    val copied = stringResource(R.string.copied)
    Panel {
        Note(stringResource(R.string.link), modifier = Modifier.padding(top = 6.dp))
        SelectionContainer { Text(url, maxLines = 4, overflow = TextOverflow.Ellipsis) }
        QuietButton(
            stringResource(R.string.copy_link),
            {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("link", url))
                message(copied)
            },
            Modifier.padding(vertical = 8.dp),
        )
    }
}

@Composable
private fun Checksums(details: JSONObject) {
    val expected = if (details.isNull("checksumExpected")) null else details.getString("checksumExpected")
    val actual = if (details.isNull("checksumActual")) null else details.getString("checksumActual")
    Panel {
        expected?.let { Fact(stringResource(R.string.checksum_expected), it) }
        actual?.let { Fact(stringResource(R.string.checksum_actual), it) }
        if (expected != null && expected.equals(actual, ignoreCase = true)) {
            Note(stringResource(R.string.checksum_match), palette.blue, Modifier.padding(bottom = 8.dp))
        }
    }
}

@Composable
private fun SavedFile(file: Saved, message: (String) -> Unit) {
    val context = LocalContext.current
    val cant = stringResource(R.string.cant_open)
    val shape = RoundedCornerShape(12.dp)
    Box(
        Modifier.fillMaxWidth().clip(shape).focusRing(shape)
            .clickable {
                if (!context.tryStart(openIntent(context, Uri.parse(file.uri), file.name))) message(cant)
            }
            .heightIn(min = 48.dp).padding(horizontal = 16.dp),
        Alignment.CenterStart,
    ) { Text(file.name, color = palette.blue) }
}
