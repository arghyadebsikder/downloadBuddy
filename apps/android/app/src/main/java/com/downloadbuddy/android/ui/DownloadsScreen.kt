package com.downloadbuddy.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.vectorResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.downloadbuddy.android.Download
import com.downloadbuddy.android.Filter
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Transfers
import com.downloadbuddy.android.fileUri
import com.downloadbuddy.android.formatSpeed
import com.downloadbuddy.android.matches
import com.downloadbuddy.android.openIntent
import com.downloadbuddy.android.percent
import com.downloadbuddy.android.progressText
import com.downloadbuddy.android.shareIntent
import kotlinx.coroutines.launch

/** Everything a row or the details screen can do with one download. */
class Actions(
    val open: (Download) -> Unit,
    val share: (Download) -> Unit,
    val pause: (String) -> Unit,
    val resume: (String) -> Unit,
    val stopSeeding: (String) -> Unit,
    val stopRecording: (String) -> Unit,
)

@Composable
fun rememberActions(onDetails: (String) -> Unit, onMessage: (String) -> Unit): Actions {
    val app = rememberApp()
    val context = LocalContext.current
    fun uris(d: Download) = app.prefs.saved(d.id).map { android.net.Uri.parse(it.uri) }
        .ifEmpty { listOfNotNull(fileUri(context, d)) }
    return Actions(
        open = { d ->
            val all = uris(d)
            val opened = all.size == 1 && context.tryStart(openIntent(context, all[0], d.name))
            when {
                opened -> {}
                all.size > 1 -> onDetails(d.id) // a torrent with several files: pick one there
                else -> onMessage(context.getString(R.string.cant_open))
            }
        },
        share = { d ->
            val all = uris(d)
            if (all.isEmpty() || !context.tryStart(shareIntent(context, all, d.name))) {
                onMessage(context.getString(R.string.cant_open))
            }
        },
        pause = { id -> app.act { it.pause(listOf(id)) } },
        resume = { id ->
            Transfers.ensure(app)
            app.act { it.resume(listOf(id)) }
        },
        stopSeeding = { id -> app.act { it.stopSeeding(listOf(id)) } },
        stopRecording = { id -> app.act { it.stopRecording(id) } },
    )
}

@Composable
fun stateColor(d: Download): Color {
    val c = LocalStatus.current
    return when {
        d.seeding != null -> c.active
        d.state == "downloading" -> c.active
        d.state == "verifying" -> c.process
        d.state == "completed" -> c.done
        d.state == "failed" -> c.error
        d.state == "waiting" || d.state == "paused" || d.state == "linkExpired" -> c.wait
        else -> c.idle
    }
}

/** Icon plus words, so a state never relies on colour alone. */
@Composable
private fun stateIcon(d: Download): ImageVector = when {
    d.seeding != null -> ImageVector.vectorResource(R.drawable.ic_upload)
    d.state == "downloading" -> ImageVector.vectorResource(R.drawable.ic_download)
    d.state == "completed" || d.state == "verifying" -> Icons.Default.CheckCircle
    d.state == "failed" || d.state == "linkExpired" -> Icons.Default.Warning
    d.state == "paused" -> ImageVector.vectorResource(R.drawable.ic_pause)
    d.state == "probing" -> Icons.Default.Refresh
    else -> ImageVector.vectorResource(R.drawable.ic_clock)
}

private fun kindIcon(d: Download) = when {
    d.kind == "torrent" -> R.drawable.ic_torrent
    d.category == "video" -> R.drawable.ic_video
    d.category == "music" -> R.drawable.ic_music
    d.category == "compressed" -> R.drawable.ic_archive
    else -> R.drawable.ic_file
}

/** The line under the name. */
@Composable
fun statusText(d: Download, saving: Float?): String {
    val context = LocalContext.current
    val seeding = d.seeding
    return when {
        saving != null -> stringResource(R.string.saving) + " ${(saving * 100).toInt()}%"
        seeding != null -> stringResource(R.string.row_seeding, seeding.ratio, formatSpeed(seeding.upSpeed))
        else -> progressText(context, d)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DownloadsScreen(onDetails: (String) -> Unit, onSettings: () -> Unit, onAdd: () -> Unit, onRefresh: (String) -> Unit) {
    val app = rememberApp()
    val context = LocalContext.current
    val items by app.repo.items.collectAsStateWithLifecycle()
    val loaded by app.repo.loaded.collectAsStateWithLifecycle()
    val hidden by app.repo.hidden.collectAsStateWithLifecycle()
    val publishing by app.repo.publishing.collectAsStateWithLifecycle()
    var filter by rememberSaveable { mutableStateOf(Filter.ALL) }
    var selected by rememberSaveable { mutableStateOf(listOf<String>()) }
    var deleting by remember { mutableStateOf<List<String>?>(null) }
    var deletingFiles by remember { mutableStateOf(false) } // "Delete file" starts with the box ticked
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val message: (String) -> Unit = { scope.launch { snackbar.showSnackbar(it) } }
    val actions = rememberActions(onDetails, message)
    val visible = items.filter { it.id !in hidden && it.matches(filter) }
    val listState = rememberLazyListState()
    val atTop by remember { derivedStateOf { listState.firstVisibleItemIndex == 0 } }

    LaunchedEffect(Unit) { app.repo.notices.collect { snackbar.showSnackbar(it) } }
    BackHandler(selected.isNotEmpty()) { selected = emptyList() }

    fun toggle(id: String) {
        selected = if (id in selected) selected - id else selected + id
    }

    fun swipe(d: Download) {
        if (d.id in app.repo.hidden.value) return
        app.repo.removeLater(d.id)
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            val result = snackbar.showSnackbar(
                context.getString(R.string.removed, d.name),
                context.getString(R.string.undo),
                duration = SnackbarDuration.Short,
            )
            if (result == SnackbarResult.ActionPerformed) app.repo.undoRemove(d.id)
        }
    }

    /** Moves within the queue: the unfinished ones, in the order they start. */
    fun move(d: Download, up: Boolean) {
        val queue = items.filter { !it.done && it.id !in hidden }
        val i = queue.indexOfFirst { it.id == d.id }
        if (i < 0 || (up && i == 0) || (!up && i == queue.lastIndex)) return
        val before = if (up) queue[i - 1].id else queue.getOrNull(i + 2)?.id
        app.act { it.reorder(listOf(d.id), before) }
    }

    val barColors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background)
    Scaffold(
        topBar = {
            if (selected.isEmpty()) {
                TopAppBar(
                    title = { Text(stringResource(R.string.downloads)) },
                    colors = barColors,
                    actions = {
                        IconButton(onClick = onSettings) {
                            Icon(Icons.Default.Settings, stringResource(R.string.settings))
                        }
                    },
                )
            } else {
                TopAppBar(
                    title = { Text(stringResource(R.string.selected_count, selected.size)) },
                    colors = barColors,
                    navigationIcon = {
                        IconButton(onClick = { selected = emptyList() }) {
                            Icon(Icons.Default.Close, stringResource(R.string.cancel))
                        }
                    },
                    actions = {
                        IconButton(onClick = {
                            val ids = selected
                            Transfers.ensure(app)
                            app.act { it.resume(ids) }
                            selected = emptyList()
                        }) { Icon(Icons.Default.PlayArrow, stringResource(R.string.resume)) }
                        IconButton(onClick = {
                            val ids = selected
                            app.act { it.pause(ids) }
                            selected = emptyList()
                        }) { Icon(ImageVector.vectorResource(R.drawable.ic_pause), stringResource(R.string.pause)) }
                        IconButton(onClick = { deletingFiles = false; deleting = selected }) {
                            Icon(Icons.Default.Delete, stringResource(R.string.remove))
                        }
                    },
                )
            }
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                text = { Text(stringResource(R.string.add)) },
                icon = { Icon(Icons.Default.Add, stringResource(R.string.add)) },
                onClick = onAdd,
                expanded = atTop,
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxSize()) {
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (f in Filter.entries) {
                    FilterChip(
                        selected = filter == f,
                        onClick = { filter = f },
                        label = { Text(filterName(f)) },
                    )
                }
            }
            if (visible.isEmpty()) {
                if (loaded) Empty(items.isEmpty()) else Box(Modifier.fillMaxSize(), Alignment.Center) {
                    Note(stringResource(R.string.starting))
                }
            } else {
                LazyColumn(state = listState, contentPadding = PaddingValues(bottom = 88.dp)) {
                    items(visible, key = { it.id }) { d ->
                        val current by rememberUpdatedState(d)
                        val dismiss = rememberSwipeToDismissBoxState(
                            confirmValueChange = {
                                if (it == SwipeToDismissBoxValue.EndToStart) swipe(current)
                                false // the row goes because it is hidden, not by staying swiped
                            },
                        )
                        SwipeToDismissBox(
                            state = dismiss,
                            enableDismissFromStartToEnd = false,
                            enableDismissFromEndToStart = selected.isEmpty(),
                            backgroundContent = {
                                Box(
                                    Modifier.fillMaxSize().background(MaterialTheme.colorScheme.error).padding(end = 24.dp),
                                    Alignment.CenterEnd,
                                ) {
                                    if (dismiss.dismissDirection == SwipeToDismissBoxValue.EndToStart) {
                                        Icon(Icons.Default.Delete, null, tint = MaterialTheme.colorScheme.onError)
                                    }
                                }
                            },
                        ) {
                            DownloadRow(
                                d = d,
                                saving = publishing[d.id],
                                selected = d.id in selected,
                                selecting = selected.isNotEmpty(),
                                actions = actions,
                                onClick = { if (selected.isEmpty()) onDetails(d.id) else toggle(d.id) },
                                onLongClick = { toggle(d.id) },
                                onRefresh = { onRefresh(d.id) },
                                onMove = { up -> move(d, up) },
                                onRemove = { swipe(d) },
                                onDelete = { deletingFiles = true; deleting = listOf(d.id) },
                            )
                        }
                    }
                }
            }
        }
    }

    deleting?.let { ids ->
        DeleteDialog(ids.size, onDismiss = { deleting = null }, deleteFiles = deletingFiles) { files ->
            app.repo.remove(ids, files)
            selected = emptyList()
        }
    }
}

@Composable
fun DeleteDialog(count: Int, onDismiss: () -> Unit, deleteFiles: Boolean = false, onDelete: (files: Boolean) -> Unit) {
    var files by remember { mutableStateOf(deleteFiles) }
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(androidx.compose.ui.res.pluralStringResource(R.plurals.confirm_remove, count, count)) },
        text = { CheckRow(files, stringResource(R.string.delete_files_too), { files = !files }) },
        confirmButton = {
            androidx.compose.material3.TextButton(onClick = { onDelete(files); onDismiss() }) {
                Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            androidx.compose.material3.TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
        },
    )
}

@Composable
private fun filterName(f: Filter) = stringResource(
    when (f) {
        Filter.ALL -> R.string.filter_all
        Filter.ACTIVE -> R.string.filter_active
        Filter.QUEUED -> R.string.filter_queued
        Filter.DONE -> R.string.filter_done
        Filter.FAILED -> R.string.filter_failed
    },
)

@Composable
private fun Empty(nothing: Boolean) {
    Column(
        Modifier.fillMaxSize().padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(
            ImageVector.vectorResource(R.drawable.ic_download),
            null,
            Modifier.size(64.dp),
            tint = MaterialTheme.colorScheme.primary,
        )
        Text(
            stringResource(if (nothing) R.string.empty_title else R.string.empty_filter_title),
            Modifier.padding(top = 16.dp),
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            stringResource(if (nothing) R.string.empty_hint else R.string.empty_filter_hint),
            Modifier.padding(top = 8.dp),
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DownloadRow(
    d: Download,
    saving: Float?,
    selected: Boolean,
    selecting: Boolean,
    actions: Actions,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onRefresh: () -> Unit,
    onMove: (up: Boolean) -> Unit,
    onRemove: () -> Unit,
    onDelete: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    val color = stateColor(d)
    Row(
        Modifier
            .fillMaxWidth()
            .background(
                if (selected) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.background,
            )
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(start = 16.dp, top = 8.dp, bottom = 8.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (selected) Icons.Default.CheckCircle else ImageVector.vectorResource(kindIcon(d)),
            null,
            Modifier.size(24.dp),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(d.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!d.done || saving != null) {
                val fraction = saving ?: percent(d.downloaded, d.size)?.let { it / 100f }
                val bar = Modifier.fillMaxWidth().padding(vertical = 4.dp).height(4.dp).clip(MaterialTheme.shapes.small)
                val barColor = if (d.state == "paused") LocalStatus.current.waitBar else color
                if (fraction == null && d.running) {
                    LinearProgressIndicator(bar, color = barColor)
                } else {
                    LinearProgressIndicator(progress = { fraction ?: 0f }, bar, color = barColor, drawStopIndicator = {})
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(stateIcon(d), null, Modifier.size(14.dp), tint = color)
                Text(
                    statusText(d, saving),
                    Modifier.padding(start = 4.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = color,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (!selecting) {
            when {
                d.state == "linkExpired" -> IconButton(onClick = onRefresh) {
                    Icon(Icons.Default.Refresh, stringResource(R.string.refresh_link))
                }
                d.state == "paused" || d.state == "failed" -> IconButton(onClick = { actions.resume(d.id) }) {
                    Icon(Icons.Default.PlayArrow, stringResource(R.string.resume))
                }
                !d.done -> IconButton(onClick = { actions.pause(d.id) }) {
                    Icon(ImageVector.vectorResource(R.drawable.ic_pause), stringResource(R.string.pause))
                }
                else -> Box(Modifier.width(8.dp))
            }
            Box {
                IconButton(onClick = { menu = true }) { Icon(Icons.Default.MoreVert, stringResource(R.string.more)) }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    @Composable
                    fun item(label: Int, run: () -> Unit) =
                        DropdownMenuItem(text = { Text(stringResource(label)) }, onClick = { menu = false; run() })
                    if (d.done) {
                        item(R.string.open) { actions.open(d) }
                        item(R.string.share) { actions.share(d) }
                    } else {
                        item(R.string.move_up) { onMove(true) }
                        item(R.string.move_down) { onMove(false) }
                    }
                    if (d.seeding != null) item(R.string.stop_seeding) { actions.stopSeeding(d.id) }
                    if (d.live && d.running) item(R.string.stop_recording) { actions.stopRecording(d.id) }
                    if (d.kind == "http" && (d.state == "failed" || d.state == "paused" || d.state == "waiting")) {
                        item(R.string.refresh_link, onRefresh)
                    }
                    item(R.string.remove, onRemove)
                    item(R.string.delete_file, onDelete)
                }
            }
        }
    }
}
