package com.downloadbuddy.android.ui

import android.content.ClipDescription
import android.content.ClipboardManager
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.vectorResource
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.LinkKind
import com.downloadbuddy.android.PLAYLIST_PRESETS
import com.downloadbuddy.android.Quality
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Request
import com.downloadbuddy.android.ffi.FfiException
import com.downloadbuddy.android.ffi.checkChecksum
import com.downloadbuddy.android.ffi.firstUrl
import com.downloadbuddy.android.formatDuration
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.linkKind
import com.downloadbuddy.android.objects
import com.downloadbuddy.android.parseQualities
import com.downloadbuddy.android.pickPreset
import com.downloadbuddy.android.presetHeight
import com.downloadbuddy.android.strings
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

private sealed interface Check {
    data object Idle : Check
    data object Checking : Check

    /** A plain file. `page`: it looks like a web page. */
    data class File(val info: JSONObject, val page: Boolean = false) : Check

    /** The engine's Resolution of a video, stream or playlist link. */
    data class Media(val res: JSONObject) : Check

    data class Bad(val message: String) : Check
}

private fun cookiesAllowed(headers: List<Pair<String, String>>, settings: JSONObject) =
    headers.filter { settings.optBoolean("mediaCookies", true) || !it.first.equals("Cookie", ignoreCase = true) }

/** What is behind the link: a file (asked first, it's quick) or something yt-dlp has to look at. */
private suspend fun inspect(app: BuddyApp, url: String, request: Request.Link): Check {
    var probed: JSONObject? = null
    var failure = ""
    try {
        probed = JSONObject(app.io { it.probe(url, headersJson(request.headers)) })
    } catch (e: FfiException.Failed) {
        failure = e.detail
    }
    val mime = probed?.takeUnless { it.isNull("mime") }?.getString("mime")?.lowercase().orEmpty()
    val page = listOf("html", "xml", "mpegurl", "dash").any { it in mime }
    if (probed != null && mime.isNotEmpty() && !page) return Check.File(probed)
    return try {
        val res = JSONObject(
            app.io {
                val headers = cookiesAllowed(request.headers, JSONObject(it.settings()))
                it.resolve(url, headersJson(headers), false)
            },
        )
        when (res.getString("kind")) {
            "direct" -> probed?.let { Check.File(it) } ?: Check.Bad(failure)
            "unsupported" -> probed?.let { Check.File(it, page = true) } ?: Check.Media(res)
            else -> Check.Media(res)
        }
    } catch (e: FfiException.Failed) {
        probed?.let { Check.File(it, page = true) } ?: Check.Bad(e.detail)
    }
}

/** The Add sheet and the Video sheet: the link decides which one it turns out to be. */
@Composable
fun LinkSheet(request: Request.Link, onTorrent: (Request) -> Unit, onClose: () -> Unit) {
    val app = rememberApp()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val gate = rememberStartGate()
    var url by rememberSaveable { mutableStateOf(request.url) }
    var check by remember { mutableStateOf<Check>(Check.Idle) }
    var retry by remember { mutableStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var settings by remember { mutableStateOf(JSONObject()) }
    var name by remember { mutableStateOf(request.name.orEmpty()) }
    var checksum by remember { mutableStateOf("") }
    var dest by remember { mutableStateOf<String?>(null) }
    var wifi by remember { mutableStateOf(false) }
    var duplicateSeen by remember { mutableStateOf(false) }
    // Video choices.
    var preset by remember { mutableStateOf<String?>(null) }
    var format by remember { mutableStateOf<String?>(null) }
    var height by remember { mutableStateOf<Int?>(null) }
    var audioOnly by remember { mutableStateOf(false) }
    var subs by remember { mutableStateOf<Boolean?>(null) }
    var moreFormats by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<Int>()) }

    LaunchedEffect(Unit) { settings = JSONObject(app.io { it.settings() }) }
    LaunchedEffect(url, retry) {
        val link = url.trim()
        error = null
        check = Check.Idle
        duplicateSeen = false
        name = request.name.orEmpty()
        when (linkKind(link)) {
            LinkKind.MAGNET, LinkKind.TORRENT -> onTorrent(Request.Torrent(url = link, headers = request.headers))
            LinkKind.NONE -> {}
            LinkKind.WEB -> {
                if (link != request.url) delay(700) // still typing
                check = Check.Checking
                val result = inspect(app, link, request)
                if (result is Check.File) {
                    if (result.info.optString("mime").startsWith("application/x-bittorrent")) {
                        onTorrent(Request.Torrent(url = link, headers = request.headers))
                        return@LaunchedEffect
                    }
                    if (request.name == null) name = result.info.optString("suggestedName")
                }
                if (result is Check.Media && result.res.getString("kind") == "playlist") {
                    picked = (0 until result.res.getJSONArray("entries").length()).toSet()
                }
                check = result
            }
        }
    }

    val clipboard = context.getSystemService(ClipboardManager::class.java)
    // Only its type is looked at until the chip is pressed.
    val clipHasText = remember {
        clipboard.primaryClipDescription?.let {
            it.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN) || it.hasMimeType("text/*")
        } == true
    }

    fun paste() {
        val text = clipboard.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
        val found = firstUrl(text)
        if (found != null) url = found else error = context.getString(R.string.no_link_copied)
    }

    /** Adds what `add` returns the ids of, then closes. */
    fun start(add: (com.downloadbuddy.android.ffi.BuddyEngine) -> List<String>) = gate {
        busy = true
        error = null
        scope.launch {
            try {
                started(app, app.io(add), dest, wifi)
                onClose()
            } catch (e: FfiException.Failed) {
                error = e.detail
                busy = false
            }
        }
    }

    fun addFile() {
        val link = url.trim()
        // Ask once before adding the same link again.
        if (!duplicateSeen && app.repo.all().any { it.url == link && it.state != "failed" }) {
            duplicateSeen = true
            error = context.getString(R.string.duplicate)
            return
        }
        val begin = !(wifi && !app.constraints.unmetered)
        start { listOf(it.add(addJson(link, request.headers, request.source, name, checksum, begin))) }
    }

    fun mediaSpec(title: String?, thumbnail: String?, live: Boolean, chosen: String) = JSONObject()
        .put("preset", chosen)
        .put("formatId", format ?: JSONObject.NULL)
        .put("container", settings.optString("mediaContainer", "mp4"))
        .put("subs", subs ?: settings.optBoolean("mediaSubs"))
        .put("subLangs", "en.*,en")
        .put("title", title ?: JSONObject.NULL)
        .put("thumbnail", thumbnail ?: JSONObject.NULL)
        .put("live", live)
        .toString()

    val current = check
    val res = (current as? Check.Media)?.res
    val kind = res?.getString("kind")
    val live = res?.optBoolean("live") == true
    val title = stringResource(
        when {
            live -> R.string.record_live
            kind == "playlist" -> R.string.playlist_title
            kind != null -> R.string.video_title
            else -> R.string.add_title
        },
    )
    val checksumOk = checksum.isBlank() || checkChecksum(checksum.trim()) != null
    val downloadable = kind == "media" || kind == "stream" || (kind == "playlist" && picked.isNotEmpty())

    fun download() {
        val link = url.trim()
        val headers = cookiesAllowed(request.headers, settings)
        val json = headersJson(headers)
        val r = res ?: return
        when (kind) {
            "media" -> {
                val chosen = pickPreset(preset ?: settings.optString("mediaQuality", "best"), parseQualities(r))
                val spec = mediaSpec(
                    r.optString("title"),
                    if (r.isNull("thumbnail")) null else r.getString("thumbnail"),
                    live,
                    chosen,
                )
                val page = r.optString("url").ifEmpty { link }
                start { listOf(it.addMedia(page, spec, json, null, request.source)) }
            }
            "playlist" -> {
                val entries = r.getJSONArray("entries").objects()
                val chosen = preset ?: settings.optString("mediaQuality", "best")
                val jobs = picked.sorted().map {
                    entries[it].getString("url") to mediaSpec(entries[it].optString("title"), null, false, chosen)
                }
                start { engine -> jobs.map { (u, spec) -> engine.addMedia(u, spec, json, null, request.source) } }
            }
            "stream" -> {
                val spec = JSONObject()
                    .put("height", height ?: JSONObject.NULL)
                    .put("audioOnly", audioOnly)
                    .put("title", request.name ?: JSONObject.NULL)
                    .toString()
                start { listOf(it.addStream(link, spec, json, null, request.source)) }
            }
        }
    }

    SheetBody(
        title,
        buttons = {
            TextButton(onClick = onClose) { Text(stringResource(R.string.cancel)) }
            when {
                current is Check.Media -> if (downloadable) {
                    Button(onClick = ::download, enabled = !busy, shape = MaterialTheme.shapes.small) {
                        Text(
                            when {
                                kind == "playlist" -> pluralStringResource(R.plurals.download_n, picked.size, picked.size)
                                live -> stringResource(R.string.record_live)
                                else -> stringResource(R.string.download)
                            },
                        )
                    }
                }
                else -> Button(
                    onClick = ::addFile,
                    enabled = linkKind(url) == LinkKind.WEB && !busy && checksumOk && current != Check.Checking,
                    shape = MaterialTheme.shapes.small,
                ) { Text(stringResource(if (current is Check.Bad) R.string.try_anyway else R.string.download)) }
            }
        },
    ) {
        if (request.url.isEmpty()) {
            item {
                OutlinedTextField(
                    url,
                    { url = it },
                    Modifier.fillMaxWidth(),
                    label = { Text(stringResource(R.string.link)) },
                    maxLines = 3,
                )
            }
            if (clipHasText && url.isEmpty()) {
                item {
                    AssistChip(
                        onClick = ::paste,
                        label = { Text(stringResource(R.string.paste_link)) },
                        leadingIcon = { Icon(ImageVector.vectorResource(R.drawable.ic_paste), null) },
                    )
                }
            }
        } else if (kind == null) {
            item { Note(url) }
        }
        if (url.isNotBlank() && linkKind(url) == LinkKind.NONE) item { Note(stringResource(R.string.invalid_link)) }

        when (current) {
            Check.Idle -> {}
            Check.Checking -> item { Busy(stringResource(R.string.checking)) }
            is Check.Bad -> item { Note(current.message, MaterialTheme.colorScheme.error) }
            is Check.File -> {
                val info = current.info
                val size = if (info.isNull("size")) null else info.getLong("size")
                if (current.page) item { Note(stringResource(R.string.web_page), LocalStatus.current.wait) }
                item {
                    Note(
                        listOfNotNull(
                            name.ifEmpty { null },
                            size?.let { formatSize(it) },
                            context.getString(if (info.optBoolean("ranges")) R.string.resumable else R.string.not_resumable),
                        ).joinToString(" · "),
                        if (info.optBoolean("ranges")) LocalStatus.current.done else LocalStatus.current.wait,
                    )
                }
                item {
                    OutlinedTextField(
                        name,
                        { name = it },
                        Modifier.fillMaxWidth(),
                        label = { Text(stringResource(R.string.save_as)) },
                        singleLine = true,
                    )
                }
                item { FolderRow(dest) { dest = it } }
                item { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
                item {
                    OutlinedTextField(
                        checksum,
                        { checksum = it },
                        Modifier.fillMaxWidth(),
                        label = { Text(stringResource(R.string.checksum_optional)) },
                        isError = !checksumOk,
                        supportingText = {
                            Text(stringResource(if (checksumOk) R.string.checksum_hint else R.string.checksum_bad))
                        },
                        singleLine = true,
                    )
                }
            }
            is Check.Media -> {
                val r = current.res
                when (kind) {
                    "protected" -> item { Note(stringResource(R.string.protected_video), MaterialTheme.colorScheme.error) }
                    "needsSignIn" -> item { Note(stringResource(R.string.needs_sign_in), LocalStatus.current.wait) }
                    "unsupported" -> item { Note(stringResource(R.string.unsupported), LocalStatus.current.wait) }
                    "toolsMissing" -> item { Note(stringResource(R.string.tools_missing), MaterialTheme.colorScheme.error) }
                    "stream" -> {
                        val heights = r.getJSONArray("heights").let { a -> (0 until a.length()).map { a.getInt(it) } }
                        item {
                            val duration = if (r.isNull("duration")) null else formatDuration(r.getDouble("duration").toLong())
                            Note(
                                listOfNotNull(
                                    r.getString("format").uppercase(),
                                    duration,
                                    if (live) stringResource(R.string.live) else null,
                                ).joinToString(" · "),
                            )
                        }
                        item {
                            CheckRow(!audioOnly && height == null, stringResource(R.string.q_best), {
                                audioOnly = false
                                height = null
                            }, radio = true)
                        }
                        items(heights.size) { i ->
                            val h = heights[i]
                            CheckRow(!audioOnly && height == h, "${h}p", { audioOnly = false; height = h }, radio = true)
                        }
                        if (r.optBoolean("hasAudioOnly")) {
                            item {
                                CheckRow(audioOnly, stringResource(R.string.q_audio), {
                                    audioOnly = true
                                    height = null
                                }, radio = true)
                            }
                        }
                    }
                    "media", "playlist" -> {
                        val playlist = kind == "playlist"
                        val qualities = if (playlist) PLAYLIST_PRESETS.map { Quality(it, presetHeight(it), null) } else parseQualities(r)
                        val max = qualities.firstOrNull { it.preset == "best" }?.height ?: 0
                        val wanted = preset ?: settings.optString("mediaQuality", "best")
                        val shown = pickPreset(wanted, qualities)
                        item {
                            val entries = if (playlist) r.getJSONArray("entries").length() else 0
                            val facts = if (playlist) {
                                context.resources.getQuantityString(R.plurals.videos, entries, entries)
                            } else {
                                listOfNotNull(
                                    if (r.isNull("uploader")) null else r.getString("uploader"),
                                    if (r.isNull("duration")) null else formatDuration(r.getDouble("duration").toLong()),
                                ).joinToString(" · ")
                            }
                            Note(listOf(r.optString("title"), facts).filter { it.isNotEmpty() }.joinToString("\n"))
                        }
                        items(qualities.size) { i ->
                            val q = qualities[i]
                            val p = q.preset
                            val label = if (p == "best" && !playlist && max > 0) {
                                stringResource(R.string.q_best_at, max)
                            } else {
                                presetName(p)
                            }
                            CheckRow(
                                format == null && shown == p,
                                label,
                                { format = null; preset = p },
                                trailing = q.size?.let { "≈ " + formatSize(it) },
                                radio = true,
                            )
                        }
                        if (playlist) {
                            val entries = r.getJSONArray("entries").objects()
                            item {
                                CheckRow(picked.size == entries.size, stringResource(R.string.select_all), {
                                    picked = if (picked.size == entries.size) emptySet() else entries.indices.toSet()
                                })
                            }
                            items(entries.size) { i ->
                                val e = entries[i]
                                CheckRow(
                                    i in picked,
                                    e.optString("title"),
                                    { picked = if (i in picked) picked - i else picked + i },
                                    trailing = if (e.isNull("duration")) null else formatDuration(e.getDouble("duration").toLong()),
                                )
                            }
                        } else {
                            val languages = r.getJSONArray("subtitles").strings()
                            if (languages.isNotEmpty()) {
                                item {
                                    val on = subs ?: settings.optBoolean("mediaSubs")
                                    CheckRow(
                                        on,
                                        stringResource(R.string.include_subtitles, languages.take(4).joinToString()),
                                        { subs = !on },
                                    )
                                }
                            }
                            val formats = r.getJSONArray("formats").objects()
                                .filter { !it.isNull("vcodec") || !it.isNull("acodec") }.reversed()
                            item {
                                TextButton(onClick = { moreFormats = !moreFormats }) {
                                    Text(stringResource(R.string.more_formats))
                                }
                            }
                            if (moreFormats) {
                                items(formats.size) { i ->
                                    val f = formats[i]
                                    val id = f.getString("id")
                                    CheckRow(
                                        format == id,
                                        listOf(
                                            if (f.isNull("height")) context.getString(R.string.audio) else "${f.getInt("height")}p",
                                            f.optString("ext"),
                                            f.optString("note"),
                                        ).filter { it.isNotEmpty() }.joinToString(" · "),
                                        { format = id },
                                        trailing = if (f.isNull("size")) null else formatSize(f.getLong("size")),
                                        radio = true,
                                    )
                                }
                            }
                            if (!r.isNull("playlistUrl")) {
                                item {
                                    TextButton(onClick = {
                                        val playlistUrl = r.getString("playlistUrl")
                                        check = Check.Checking
                                        scope.launch {
                                            check = try {
                                                val json = headersJson(cookiesAllowed(request.headers, settings))
                                                val found = JSONObject(app.io { it.resolve(playlistUrl, json, true) })
                                                if (found.getString("kind") == "playlist") {
                                                    picked = (0 until found.getJSONArray("entries").length()).toSet()
                                                }
                                                Check.Media(found)
                                            } catch (e: FfiException.Failed) {
                                                Check.Bad(e.detail)
                                            }
                                        }
                                    }) { Text(stringResource(R.string.whole_playlist)) }
                                }
                            }
                        }
                    }
                }
                if (downloadable || kind == "playlist") {
                    item { FolderRow(dest) { dest = it } }
                    item { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
                }
            }
        }
        if (busy) item { Busy(stringResource(R.string.adding)) }
        error?.let { item { Note(it, MaterialTheme.colorScheme.error) } }
        if (current is Check.Bad) {
            item { TextButton(onClick = { retry++ }) { Text(stringResource(R.string.check_again)) } }
        }
    }
}

@Composable
fun presetName(preset: String) = stringResource(
    when (preset) {
        "p4320" -> R.string.q_4320
        "p2160" -> R.string.q_2160
        "p1440" -> R.string.q_1440
        "p1080" -> R.string.q_1080
        "p720" -> R.string.q_720
        "p480" -> R.string.q_480
        "p360" -> R.string.q_360
        "p240" -> R.string.q_240
        "p144" -> R.string.q_144
        "audioMp3" -> R.string.q_mp3
        "audioM4a" -> R.string.q_m4a
        else -> R.string.q_best
    },
)
