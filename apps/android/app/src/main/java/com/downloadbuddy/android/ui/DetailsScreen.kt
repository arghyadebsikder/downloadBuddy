package com.downloadbuddy.android.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import android.text.format.DateFormat
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.downloadbuddy.android.Download
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Saved
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.formatSpeed
import com.downloadbuddy.android.objects
import com.downloadbuddy.android.openIntent
import com.downloadbuddy.android.percent
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.util.Date
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DetailsScreen(id: String, onBack: () -> Unit, onRefresh: (String) -> Unit) {
    val app = rememberApp()
    val items by app.repo.items.collectAsStateWithLifecycle()
    val loaded by app.repo.loaded.collectAsStateWithLifecycle()
    val publishing by app.repo.publishing.collectAsStateWithLifecycle()
    val download = items.firstOrNull { it.id == id }
    var details by remember { mutableStateOf<JSONObject?>(null) }
    var deleting by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val message: (String) -> Unit = { scope.launch { snackbar.showSnackbar(it) } }
    val actions = rememberActions({}, message)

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
        topBar = {
            TopAppBar(
                title = { Text(download?.name.orEmpty(), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val d = download ?: return@Scaffold
        LazyColumn(
            Modifier.padding(padding).fillMaxSize().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item { Ring(d, publishing[d.id]) }
            item { Buttons(d, actions, onRefresh = { onRefresh(d.id) }, onDelete = { deleting = true }) }
            item { Facts(d) }
            item { LinkFact(d.url, message) }
            val more = details
            if (more != null) {
                item { Checksums(more) }
                val saved = app.prefs.saved(d.id)
                if (saved.size > 1) {
                    item { Header(stringResource(R.string.files)) }
                    items(saved.size) { SavedFile(saved[it], message) }
                }
                val log = more.getJSONArray("log").objects()
                if (log.isNotEmpty()) {
                    item { Header(stringResource(R.string.log)) }
                    items(log.size) { i ->
                        val line = log[i]
                        val time = DateFormat.getTimeFormat(app).format(Date(line.getLong("ts") * 1000))
                        Note("$time  ${line.getString("message")}")
                    }
                }
            }
        }
    }

    if (deleting) {
        DeleteDialog(1, onDismiss = { deleting = false }) { files ->
            app.repo.remove(listOf(id), files)
            onBack()
        }
    }
}

@Composable
private fun Ring(d: Download, saving: Float?) {
    val percent = if (d.done) 100 else percent(d.downloaded, d.size)
    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(140.dp), Alignment.Center) {
            val color = stateColor(d)
            val track = MaterialTheme.colorScheme.outlineVariant
            val fraction = saving ?: percent?.let { it / 100f }
            if (fraction == null && d.running) {
                CircularProgressIndicator(Modifier.fillMaxSize(), color = color, strokeWidth = 8.dp)
            } else {
                CircularProgressIndicator(
                    progress = { fraction ?: 0f },
                    Modifier.fillMaxSize(),
                    color = color,
                    strokeWidth = 8.dp,
                    trackColor = track,
                )
            }
            Text(percent?.let { "$it%" } ?: formatSize(d.downloaded), style = MaterialTheme.typography.titleLarge)
        }
        Text(
            statusText(d, saving),
            Modifier.padding(top = 8.dp),
            color = stateColor(d),
            textAlign = TextAlign.Center,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Buttons(d: Download, actions: Actions, onRefresh: () -> Unit, onDelete: () -> Unit) {
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        @Composable
        fun button(label: Int, run: () -> Unit) =
            OutlinedButton(onClick = run, shape = MaterialTheme.shapes.small) { Text(stringResource(label)) }
        if (d.done) {
            Button(onClick = { actions.open(d) }, shape = MaterialTheme.shapes.small) {
                Text(stringResource(R.string.open))
            }
            button(R.string.share) { actions.share(d) }
        } else if (d.state == "paused" || d.state == "failed") {
            button(R.string.resume) { actions.resume(d.id) }
        } else if (d.state != "linkExpired") {
            button(R.string.pause) { actions.pause(d.id) }
        }
        if (d.live && d.running) button(R.string.stop_recording) { actions.stopRecording(d.id) }
        if (d.seeding != null) button(R.string.stop_seeding) { actions.stopSeeding(d.id) }
        if (d.kind == "http" && d.state in listOf("linkExpired", "failed", "paused", "waiting")) {
            button(R.string.refresh_link, onRefresh)
        }
        TextButton(onClick = onDelete) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
    }
}

@Composable
private fun Fact(label: String, value: String) = Row(Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
    Text(
        label,
        Modifier.width(120.dp),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    SelectionContainer(Modifier.weight(1f)) { Text(value, style = MaterialTheme.typography.bodySmall) }
}

@Composable
private fun Facts(d: Download) {
    val app = rememberApp()
    Column {
        d.errorMessage?.let { Fact(stringResource(R.string.problem), it) }
        Fact(
            stringResource(R.string.size),
            if (d.done) d.size?.let { formatSize(it) } ?: "—"
            else "${formatSize(d.downloaded)} / ${d.size?.let { formatSize(it) } ?: "—"}",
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
                Fact(stringResource(R.string.uploaded), "${formatSize(it.uploaded)} · ${formatSpeed(it.upSpeed)}")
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
    Column {
        Header(stringResource(R.string.link))
        SelectionContainer {
            Text(url, style = MaterialTheme.typography.bodySmall, maxLines = 4, overflow = TextOverflow.Ellipsis)
        }
        TextButton(onClick = {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("link", url))
            message(copied)
        }) { Text(stringResource(R.string.copy_link)) }
    }
}

@Composable
private fun Checksums(details: JSONObject) {
    val expected = if (details.isNull("checksumExpected")) null else details.getString("checksumExpected")
    val actual = if (details.isNull("checksumActual")) null else details.getString("checksumActual")
    Column {
        expected?.let { Fact(stringResource(R.string.checksum_expected), it) }
        actual?.let { Fact(stringResource(R.string.checksum_actual), it) }
        if (expected != null && expected.equals(actual, ignoreCase = true)) {
            Note(stringResource(R.string.checksum_match), LocalStatus.current.done)
        }
    }
}

@Composable
private fun Header(text: String) = Column {
    HorizontalDivider(Modifier.padding(vertical = 8.dp), color = MaterialTheme.colorScheme.outlineVariant)
    Text(text, style = MaterialTheme.typography.titleSmall)
}

@Composable
private fun SavedFile(file: Saved, message: (String) -> Unit) {
    val context = LocalContext.current
    val cant = stringResource(R.string.cant_open)
    Box(
        Modifier.fillMaxWidth().heightIn(min = 40.dp).clickable {
            if (!context.tryStart(openIntent(context, Uri.parse(file.uri), file.name))) message(cant)
        },
        Alignment.CenterStart,
    ) { Text(file.name, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary) }
}
