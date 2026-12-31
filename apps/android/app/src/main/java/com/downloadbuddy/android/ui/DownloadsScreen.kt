package com.downloadbuddy.android.ui

import android.content.ClipboardManager
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.progressSemantics
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.Download
import com.downloadbuddy.android.Filter
import com.downloadbuddy.android.Group
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Totals
import com.downloadbuddy.android.Transfers
import com.downloadbuddy.android.ffi.firstUrl
import com.downloadbuddy.android.fileUri
import com.downloadbuddy.android.formatEta
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.formatSpeed
import com.downloadbuddy.android.found
import com.downloadbuddy.android.grouped
import com.downloadbuddy.android.hasTrack
import com.downloadbuddy.android.matches
import com.downloadbuddy.android.moveTarget
import com.downloadbuddy.android.openIntent
import com.downloadbuddy.android.percent
import com.downloadbuddy.android.progressText
import com.downloadbuddy.android.shareIntent
import com.downloadbuddy.android.totals
import com.downloadbuddy.android.trackFraction
import kotlinx.coroutines.launch
import java.time.LocalDate
import java.time.ZoneId

/** Everything a row or the details screen can do with one download. */
class Actions(
    val open: (Download) -> Unit,
    val share: (Download) -> Unit,
    val pause: (String) -> Unit,
    val resume: (String) -> Unit,
    val startNow: (String) -> Unit,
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
        startNow = { id ->
            Transfers.ensure(app)
            app.act { it.startNow(listOf(id)) }
        },
        stopSeeding = { id -> app.act { it.stopSeeding(listOf(id)) } },
        stopRecording = { id -> app.act { it.stopRecording(id) } },
    )
}

/** Moves within the queue: the unfinished ones, in the order they start. */
fun BuddyApp.move(id: String, up: Boolean) {
    val queue = repo.items.value.filter { !it.done && it.id !in repo.hidden.value }.map { it.id }
    val move = moveTarget(queue, id, up) ?: return
    act { it.reorder(listOf(id), move.before) }
}

fun kindIcon(d: Download) = when {
    d.kind == "torrent" -> R.drawable.ic_torrent
    d.category == "video" -> R.drawable.ic_video
    d.category == "music" -> R.drawable.ic_music
    d.category == "compressed" -> R.drawable.ic_archive
    d.category == "programs" -> R.drawable.ic_program
    d.category == "images" -> R.drawable.ic_image
    else -> R.drawable.ic_file
}

/** Amber where the person has to do something, red where it failed. */
@Composable
fun toneOf(d: Download): Color = when {
    d.state == "failed" -> palette.red
    d.state == "linkExpired" || (d.state == "waiting" && d.waitReason == "diskSpace") -> palette.amber
    else -> palette.soft
}

/** The line under a name: what is happening, in words. */
fun rowText(context: Context, d: Download, saving: Float?, startsNext: Boolean): String {
    if (saving != null) return context.getString(R.string.saving) + " ${(saving * 100).toInt()}%"
    d.seeding?.let { return context.getString(R.string.row_seeding, it.ratio, formatSpeed(it.upSpeed)) }
    val percent = percent(d.downloaded, d.size)
    val size = d.size?.let { formatSize(it) }
    val soFar = percent?.let { "$it%" } ?: formatSize(d.downloaded)
    // "40% of 412 MB" once something is there, else the size alone.
    val ofSize = if (d.downloaded > 0) {
        if (percent != null && size != null) context.getString(R.string.size_of, "$percent%", size) else soFar
    } else size
    fun join(vararg parts: String?) = parts.filterNotNull().joinToString(", ")
    return when (d.state) {
        "downloading" -> when {
            d.stage != null -> join(soFar, d.stage)
            d.live -> join(context.getString(R.string.row_recording), formatSize(d.downloaded))
            d.etaSecs != null -> join(soFar, context.getString(R.string.time_left, formatEta(d.etaSecs)))
            else -> join(soFar, d.speed.takeIf { it > 0 }?.let { formatSpeed(it) })
        }
        "queued" -> join(context.getString(if (startsNext) R.string.row_starts_next else R.string.row_waiting), ofSize)
        "paused" -> join(context.getString(R.string.state_paused), ofSize)
        "completed" -> size ?: context.getString(R.string.state_done)
        else -> progressText(context, d)
    }
}

/**
 * The signature of the design: the row is its own progress bar. A pale fill up to where the download
 * is, with a blue line under it; a gentle sweep when the size isn't known.
 */
@Composable
fun Modifier.progressFill(fraction: Float?, paused: Boolean, fill: Boolean = true): Modifier {
    val colors = palette
    val line = if (paused) colors.soft else colors.blue
    val wash = if (fill) colors.fill else Color.Transparent
    val sweep = if (fraction == null && !reducedMotion()) {
        val at by rememberInfiniteTransition(label = "sweep").animateFloat(
            initialValue = -0.35f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(tween(1800, easing = LinearEasing), RepeatMode.Restart),
            label = "sweep",
        )
        at
    } else null
    return drawBehind {
        val thick = 3.dp.toPx()
        val from: Float
        val width: Float
        when {
            fraction != null -> {
                from = 0f
                width = size.width * fraction.coerceIn(0f, 1f)
            }
            sweep != null -> {
                from = size.width * sweep
                width = size.width * 0.35f
            }
            else -> { // unknown size and no motion: the whole row, quietly
                drawRect(wash.copy(alpha = wash.alpha * 0.6f))
                return@drawBehind
            }
        }
        drawRect(wash, Offset(from, 0f), Size(width, size.height))
        drawRect(line, Offset(from, size.height - thick), Size(width, thick))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DownloadsScreen(
    onDetails: (String) -> Unit,
    onSettings: () -> Unit,
    onAdd: (pasted: String?) -> Unit,
    onRefresh: (String) -> Unit,
) {
    val app = rememberApp()
    val context = LocalContext.current
    val items by app.repo.items.collectAsStateWithLifecycle()
    val loaded by app.repo.loaded.collectAsStateWithLifecycle()
    val hidden by app.repo.hidden.collectAsStateWithLifecycle()
    val publishing by app.repo.publishing.collectAsStateWithLifecycle()
    var filter by rememberSaveable { mutableStateOf(Filter.ALL) }
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var selected by rememberSaveable { mutableStateOf(listOf<String>()) }
    var deleting by remember { mutableStateOf<List<String>?>(null) }
    var deletingFiles by remember { mutableStateOf(false) } // "Delete file" starts with the box ticked
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val message: (String) -> Unit = { scope.launch { snackbar.showSnackbar(it) } }
    val actions = rememberActions(onDetails, message)
    val shown = items.filter { it.id !in hidden }
    val visible = shown.filter { it.matches(filter) && it.found(query) }
    val today = remember(items) { LocalDate.now().atStartOfDay(ZoneId.systemDefault()).toEpochSecond() }
    val groups = grouped(visible, today)
    val startsNext = shown.filter { it.state == "queued" }.minByOrNull { it.queuePos }?.id
    val listState = rememberLazyListState()
    // A list holds on to the row it was showing first, so at the top a download that starts would
    // come in out of sight above it.
    remember(groups.map { (group, list) -> group to list.map { it.id } }) {
        Snapshot.withoutReadObservation {
            if (listState.firstVisibleItemIndex == 0 && listState.firstVisibleItemScrollOffset == 0) {
                listState.requestScrollToItem(0)
            }
        }
    }

    fun closeSearch() {
        searching = false
        query = ""
        filter = Filter.ALL // nothing stays hidden once the chips are gone
    }

    LaunchedEffect(Unit) { app.repo.notices.collect { snackbar.showSnackbar(it) } }
    BackHandler(searching) { closeSearch() }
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

    Scaffold(
        containerColor = palette.bg,
        topBar = {
            when {
                selected.isNotEmpty() -> SelectionBar(
                    count = selected.size,
                    onClose = { selected = emptyList() },
                    onResume = {
                        val ids = selected
                        Transfers.ensure(app)
                        app.act { it.resume(ids) }
                        selected = emptyList()
                    },
                    onPause = {
                        val ids = selected
                        app.act { it.pause(ids) }
                        selected = emptyList()
                    },
                    onRemove = { deletingFiles = false; deleting = selected },
                )
                searching -> SearchBar(query, { query = it }, filter, { filter = it }, ::closeSearch)
                else -> Column {
                    Header(totals(shown), shown.isEmpty(), { searching = true }, onSettings)
                    UpdateBanner()
                }
            }
        },
        bottomBar = {
            Box(Modifier.fillMaxWidth().background(palette.bg).navigationBarsPadding().padding(16.dp, 12.dp, 16.dp, 12.dp)) {
                PrimaryButton(
                    stringResource(R.string.paste_a_link),
                    onClick = {
                        // Pressing this is asking for the clipboard to be read.
                        val clipboard = context.getSystemService(ClipboardManager::class.java)
                        val text = clipboard.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString()
                        onAdd(text?.let { firstUrl(it) })
                    },
                    modifier = Modifier.fillMaxWidth(),
                    big = true,
                    icon = R.drawable.ic_link,
                )
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        if (visible.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding)) {
                if (loaded) Empty(shown.isEmpty()) else Box(Modifier.fillMaxSize(), Alignment.Center) {
                    Busy(stringResource(R.string.starting))
                }
            }
        } else {
            LazyColumn(
                Modifier.fillMaxSize(),
                state = listState,
                contentPadding = PaddingValues(
                    start = 12.dp,
                    end = 12.dp,
                    top = padding.calculateTopPadding(),
                    bottom = padding.calculateBottomPadding() + 8.dp,
                ),
            ) {
                for ((index, pair) in groups.withIndex()) {
                    val (group, list) = pair
                    // What is downloading leads the list and needs no name.
                    if (!(group == Group.DOWNLOADING && index == 0)) {
                        item(key = "group:$group") {
                            SectionHeading(groupName(group, groups.any { it.first == Group.TODAY }))
                        }
                    }
                    items(list, key = { it.id }) { d ->
                        val current by rememberUpdatedState(d)
                        val dismiss = rememberSwipeToDismissBoxState(
                            confirmValueChange = {
                                if (it == SwipeToDismissBoxValue.EndToStart) swipe(current)
                                false // the row goes because it is hidden, not by staying swiped
                            },
                        )
                        val saving = publishing[d.id]
                        val track = d.hasTrack(saving)
                        SwipeToDismissBox(
                            state = dismiss,
                            modifier = Modifier.padding(bottom = if (track) 8.dp else 0.dp),
                            enableDismissFromStartToEnd = false,
                            enableDismissFromEndToStart = selected.isEmpty(),
                            backgroundContent = {
                                if (dismiss.dismissDirection == SwipeToDismissBoxValue.EndToStart) {
                                    Box(
                                        Modifier.fillMaxSize().clip(RoundedCornerShape(if (track) 16.dp else 12.dp))
                                            .background(palette.red).padding(end = 20.dp),
                                        Alignment.CenterEnd,
                                    ) {
                                        Icon(
                                            painterResource(R.drawable.ic_trash),
                                            null,
                                            Modifier.size(22.dp),
                                            tint = MaterialTheme.colorScheme.onError,
                                        )
                                    }
                                }
                            },
                        ) {
                            DownloadRow(
                                d = d,
                                saving = saving,
                                startsNext = d.id == startsNext,
                                selected = d.id in selected,
                                selecting = selected.isNotEmpty(),
                                actions = actions,
                                onClick = { if (selected.isEmpty()) onDetails(d.id) else toggle(d.id) },
                                onLongClick = { toggle(d.id) },
                                onRefresh = { onRefresh(d.id) },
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

/** The total speed, large, and what is going on. */
@Composable
private fun Header(totals: Totals, nothing: Boolean, onSearch: () -> Unit, onSettings: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(palette.bg).statusBarsPadding()
        .padding(start = 26.dp, end = 12.dp, top = 12.dp, bottom = 16.dp),
) {
    Column(Modifier.weight(1f).semantics(mergeDescendants = true) { heading() }) {
        Text(
            if (nothing) stringResource(R.string.downloads) else formatSpeed(totals.speed),
            style = MaterialTheme.typography.displaySmall,
            maxLines = 1,
        )
        if (!nothing) {
            Text(summary(totals), Modifier.padding(top = 4.dp), color = palette.soft, fontSize = 15.sp)
        }
    }
    IconBtn(R.drawable.ic_search, stringResource(R.string.search), onSearch)
    IconBtn(R.drawable.ic_settings, stringResource(R.string.settings), onSettings)
}

/** "2 downloading, 1 waiting". */
@Composable
private fun summary(t: Totals): String {
    val parts = listOfNotNull(
        if (t.downloading > 0) stringResource(R.string.summary_downloading, t.downloading) else null,
        if (t.waiting > 0) stringResource(R.string.summary_waiting, t.waiting) else null,
    ).ifEmpty {
        listOfNotNull(
            if (t.paused > 0) stringResource(R.string.summary_paused, t.paused) else null,
            if (t.seeding > 0) stringResource(R.string.summary_seeding, t.seeding) else null,
        )
    }
    return parts.ifEmpty { listOf(stringResource(R.string.summary_idle)) }.joinToString(", ")
}

@Composable
private fun SelectionBar(count: Int, onClose: () -> Unit, onResume: () -> Unit, onPause: () -> Unit, onRemove: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(palette.bg).statusBarsPadding()
        .padding(horizontal = 12.dp, vertical = 12.dp).heightIn(min = 52.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    IconBtn(R.drawable.ic_close, stringResource(R.string.cancel), onClose)
    Text(
        stringResource(R.string.selected_count, count),
        Modifier.weight(1f).padding(start = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.titleLarge,
    )
    IconBtn(R.drawable.ic_play, stringResource(R.string.resume), onResume)
    IconBtn(R.drawable.ic_pause, stringResource(R.string.pause), onPause)
    IconBtn(R.drawable.ic_trash, stringResource(R.string.remove), onRemove)
}

/** The search box, with the views of the list under it. */
@Composable
private fun SearchBar(
    query: String,
    onQuery: (String) -> Unit,
    filter: Filter,
    onFilter: (Filter) -> Unit,
    onClose: () -> Unit,
) = Column(Modifier.fillMaxWidth().background(palette.bg).statusBarsPadding().padding(top = 12.dp, bottom = 4.dp)) {
    val focus = remember { FocusRequester() }
    var focused by rememberSaveable { mutableStateOf(false) }
    // Only when it is opened: coming back from a download's details leaves the keyboard down.
    LaunchedEffect(Unit) {
        if (!focused) {
            focused = true
            focus.requestFocus()
        }
    }
    Row(Modifier.padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        IconBtn(R.drawable.ic_back, stringResource(R.string.close_search), onClose)
        Row(
            Modifier.weight(1f).padding(start = 4.dp).clip(RoundedCornerShape(14.dp)).background(palette.mist)
                .border(1.dp, palette.line, RoundedCornerShape(14.dp)).heightIn(min = 48.dp).padding(start = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_search), null, Modifier.size(20.dp), tint = palette.soft)
            BasicTextField(
                query,
                onQuery,
                Modifier.weight(1f).padding(horizontal = 12.dp).focusRequester(focus),
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = palette.ink, fontSize = 15.sp),
                singleLine = true,
                cursorBrush = SolidColor(palette.blue),
                decorationBox = { field ->
                    if (query.isEmpty()) Text(stringResource(R.string.search_downloads), color = palette.soft, fontSize = 15.sp)
                    field()
                },
            )
            if (query.isNotEmpty()) IconBtn(R.drawable.ic_close, stringResource(R.string.cancel), { onQuery("") })
        }
    }
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (f in Filter.entries) {
            FilterChip(
                selected = filter == f,
                onClick = { onFilter(f) },
                label = { Text(filterName(f)) },
                shape = CircleShape,
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = palette.fill,
                    selectedLabelColor = palette.blue,
                ),
                border = FilterChipDefaults.filterChipBorder(
                    enabled = true,
                    selected = filter == f,
                    borderColor = palette.line,
                ),
            )
        }
    }
}

@Composable
private fun groupName(group: Group, hasToday: Boolean) = stringResource(
    when (group) {
        Group.DOWNLOADING -> R.string.group_downloading
        Group.NEEDS_YOU -> R.string.group_needs_you
        Group.WAITING -> R.string.group_waiting
        Group.PAUSED -> R.string.group_paused
        Group.TODAY -> R.string.group_today
        // "Earlier" only means something next to "today".
        Group.EARLIER -> if (hasToday) R.string.group_earlier else R.string.group_finished
    },
)

@Composable
fun DeleteDialog(count: Int, onDismiss: () -> Unit, deleteFiles: Boolean = false, onDelete: (files: Boolean) -> Unit) {
    var files by remember { mutableStateOf(deleteFiles) }
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(pluralStringResource(R.plurals.confirm_remove, count, count), style = MaterialTheme.typography.titleLarge) },
        text = { CheckRow(files, stringResource(R.string.delete_files_too), { files = !files }) },
        confirmButton = { TextLink(stringResource(R.string.remove), { onDelete(files); onDismiss() }, color = palette.red) },
        dismissButton = { TextLink(stringResource(R.string.cancel), onDismiss) },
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
        Box(
            Modifier.size(64.dp).clip(RoundedCornerShape(20.dp)).background(if (nothing) palette.blue else palette.mist),
            Alignment.Center,
        ) {
            Icon(
                painterResource(if (nothing) R.drawable.ic_download else R.drawable.ic_search),
                null,
                Modifier.size(32.dp),
                tint = if (nothing) palette.onBlue else palette.soft,
            )
        }
        Text(
            stringResource(if (nothing) R.string.empty_title else R.string.empty_filter_title),
            Modifier.padding(top = 20.dp),
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            stringResource(if (nothing) R.string.empty_hint else R.string.empty_filter_hint),
            Modifier.padding(top = 8.dp),
            textAlign = TextAlign.Center,
            color = palette.soft,
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DownloadRow(
    d: Download,
    saving: Float?,
    startsNext: Boolean,
    selected: Boolean,
    selecting: Boolean,
    actions: Actions,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onRefresh: () -> Unit,
    onRemove: () -> Unit,
    onDelete: () -> Unit,
) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    val track = d.hasTrack(saving)
    val shape = RoundedCornerShape(if (track) 16.dp else 12.dp)
    val paused = d.state == "paused" && saving == null
    val fraction = if (track) d.trackFraction(saving) else null
    val picked = selected
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(
                when {
                    track -> palette.mist
                    selected -> palette.fill
                    else -> palette.bg
                },
            )
            .then(if (track) Modifier.progressFill(fraction, paused) else Modifier)
            .then(if (selected) Modifier.border(2.dp, palette.blue, shape) else Modifier)
            .focusRing(shape)
            .combinedClickable(onClick = onClick, onLongClickLabel = stringResource(R.string.select), onLongClick = onLongClick)
            .semantics { if (picked) this.selected = true }
            .heightIn(min = if (track) 70.dp else 64.dp)
            .padding(start = 14.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(if (selected) R.drawable.ic_check else kindIcon(d)),
            null,
            Modifier.size(22.dp),
            tint = if (selected || (track && !paused)) palette.blue else palette.soft,
        )
        Column(Modifier.weight(1f).padding(start = 14.dp, end = 8.dp)) {
            Text(d.name, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                rowText(context, d, saving, startsNext),
                style = MaterialTheme.typography.bodySmall,
                color = toneOf(d),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        // With no size there is no number to say, only that it is going.
        if (track) {
            Box(Modifier.size(0.dp).then(if (fraction != null) Modifier.progressSemantics(fraction) else Modifier.progressSemantics()))
        }
        if (!selecting) {
            when {
                d.state == "linkExpired" -> {
                    QuietButton(stringResource(R.string.refresh), onRefresh, Modifier.padding(end = 10.dp), height = 40.dp)
                }
                d.state == "failed" -> {
                    QuietButton(stringResource(R.string.retry), { actions.resume(d.id) }, Modifier.padding(end = 10.dp), height = 40.dp)
                }
                d.done -> {
                    Box {
                        IconBtn(R.drawable.ic_more, stringResource(R.string.more), { menu = true })
                        DropdownMenu(menu, onDismissRequest = { menu = false }) {
                            @Composable
                            fun item(label: Int, run: () -> Unit) =
                                DropdownMenuItem(text = { Text(stringResource(label)) }, onClick = { menu = false; run() })
                            item(R.string.open) { actions.open(d) }
                            item(R.string.share) { actions.share(d) }
                            if (d.seeding != null) item(R.string.stop_seeding) { actions.stopSeeding(d.id) }
                            item(R.string.remove, onRemove)
                            item(R.string.delete_file, onDelete)
                        }
                    }
                }
                d.state == "paused" -> IconBtn(R.drawable.ic_play, stringResource(R.string.resume), { actions.resume(d.id) })
                d.state == "queued" -> IconBtn(R.drawable.ic_play, stringResource(R.string.start_now), { actions.startNow(d.id) })
                // Waiting for Wi-Fi or power can't be hurried; anything else can be tried again now.
                d.state == "waiting" && !d.held ->
                    IconBtn(R.drawable.ic_play, stringResource(R.string.retry_now), { actions.resume(d.id) })
                d.live && d.running ->
                    IconBtn(R.drawable.ic_stop, stringResource(R.string.stop_recording), { actions.stopRecording(d.id) })
                else -> IconBtn(R.drawable.ic_pause, stringResource(R.string.pause), { actions.pause(d.id) })
            }
        }
    }
}
