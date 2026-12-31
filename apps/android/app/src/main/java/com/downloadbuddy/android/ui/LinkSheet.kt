package com.downloadbuddy.android.ui

import android.content.ClipDescription
import android.content.ClipboardManager
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.Check
import com.downloadbuddy.android.LinkClass
import com.downloadbuddy.android.LinkKind
import com.downloadbuddy.android.PLAYLIST_PRESETS
import com.downloadbuddy.android.Preview
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Request
import com.downloadbuddy.android.Show
import com.downloadbuddy.android.ffi.BuddyEngine
import com.downloadbuddy.android.ffi.FfiException
import com.downloadbuddy.android.ffi.checkChecksum
import com.downloadbuddy.android.ffi.firstUrl
import com.downloadbuddy.android.ffi.linkClass
import com.downloadbuddy.android.formatDuration
import com.downloadbuddy.android.formatSize
import com.downloadbuddy.android.hostOf
import com.downloadbuddy.android.instantPresets
import com.downloadbuddy.android.isPaste
import com.downloadbuddy.android.linkClassOf
import com.downloadbuddy.android.linkKind
import com.downloadbuddy.android.objects
import com.downloadbuddy.android.parsePreview
import com.downloadbuddy.android.parseQualities
import com.downloadbuddy.android.pickPreset
import com.downloadbuddy.android.shows
import com.downloadbuddy.android.strings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/** A link being typed is looked up once the typing stops for this long. */
private const val TYPING_PAUSE = 650L

/** Download can be pressed after this, even if the picture and title haven't come. */
private const val PREVIEW_WAIT = 1500L

private fun cookiesAllowed(headers: List<Pair<String, String>>, settings: JSONObject) =
    headers.filter { settings.optBoolean("mediaCookies", true) || !it.first.equals("Cookie", ignoreCase = true) }

/**
 * What is behind the link: a file (asked first, it's quick) or something yt-dlp has to look at. A video
 * site's page goes straight to yt-dlp: asking it about a file first would only make the person wait.
 */
private suspend fun inspect(app: BuddyApp, url: String, request: Request.Link, cls: LinkClass): Check {
    var asked = false
    var probed: JSONObject? = null
    var failure = ""
    suspend fun probe(): JSONObject? {
        if (!asked) {
            asked = true
            try {
                probed = JSONObject(app.io { it.probe(url, headersJson(request.headers)) })
            } catch (e: FfiException.Failed) {
                failure = e.detail
            }
        }
        return probed
    }
    if (cls == LinkClass.OTHER) {
        val info = probe()
        val mime = info?.takeUnless { it.isNull("mime") }?.getString("mime")?.lowercase().orEmpty()
        val page = listOf("html", "xml", "mpegurl", "dash").any { it in mime }
        if (info != null && mime.isNotEmpty() && !page) return Check.File(info)
    }
    return try {
        val res = JSONObject(
            app.io {
                val headers = cookiesAllowed(request.headers, JSONObject(it.settings()))
                it.resolve(url, headersJson(headers), false)
            },
        )
        when (res.getString("kind")) {
            "direct" -> probe()?.let { Check.File(it) } ?: Check.Bad(failure)
            "unsupported" -> probe()?.let { Check.File(it, page = true) } ?: Check.Media(res)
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
    // Whether the link arrived whole (shared, pasted) or is being typed.
    var whole by remember { mutableStateOf(true) }
    var changing by rememberSaveable { mutableStateOf(false) }
    var check by remember { mutableStateOf<Check>(Check.Idle) }
    var cls by remember { mutableStateOf(LinkClass.OTHER) }
    var preview by remember { mutableStateOf<Preview?>(null) }
    var ready by remember { mutableStateOf(false) }
    var wholePlaylist by remember { mutableStateOf(false) }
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
    var listing by remember { mutableStateOf<Job?>(null) }
    // A link that didn't come from a page or another app can be swapped for another one.
    val editable = request.url.isEmpty() || request.pasted

    fun pickAll(found: Check) {
        if (found is Check.Media && found.res.getString("kind") == "playlist") {
            picked = (0 until found.res.getJSONArray("entries").length()).toSet()
        }
    }

    LaunchedEffect(Unit) { settings = JSONObject(app.io { it.settings() }) }
    LaunchedEffect(url, retry) {
        val link = url.trim()
        // A playlist asked for under an earlier link must not answer for this one.
        listing?.cancel()
        error = null
        check = Check.Idle
        cls = LinkClass.OTHER
        preview = null
        ready = false
        wholePlaylist = false
        format = null
        duplicateSeen = false
        name = request.name.orEmpty()
        when (linkKind(link)) {
            LinkKind.MAGNET, LinkKind.TORRENT -> {
                // One being typed is a magnet from its ninth character on.
                if (!whole) delay(TYPING_PAUSE)
                onTorrent(Request.Torrent(url = link, headers = request.headers, changeable = editable))
            }
            LinkKind.NONE -> {}
            LinkKind.WEB -> {
                if (!whole) delay(TYPING_PAUSE)
                val found = linkClassOf(linkClass(link))
                cls = found
                check = Check.Checking
                if (found != LinkClass.OTHER) {
                    // The title and picture come long before the qualities do.
                    launch {
                        preview = try {
                            parsePreview(
                                app.io {
                                    val headers = cookiesAllowed(request.headers, JSONObject(it.settings()))
                                    it.preview(link, headersJson(headers))
                                },
                            )
                        } catch (e: CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            null // the sheet does without them
                        }
                        ready = true
                    }
                    launch {
                        delay(PREVIEW_WAIT)
                        ready = true
                    }
                }
                val result = inspect(app, link, request, found)
                if (result is Check.File) {
                    if (result.info.optString("mime").startsWith("application/x-bittorrent")) {
                        onTorrent(Request.Torrent(url = link, headers = request.headers, changeable = editable))
                        return@LaunchedEffect
                    }
                    if (request.name == null) name = result.info.optString("suggestedName")
                }
                pickAll(result)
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
        if (found != null) {
            whole = true
            url = found
        } else {
            error = context.getString(R.string.no_link_copied)
        }
    }

    /** Adds what `add` returns the ids of, then closes. */
    fun start(add: (BuddyEngine) -> List<String>) = gate {
        busy = true
        error = null
        val folder = dest
        val wifiOnly = wifi
        // On the app's scope: closing the sheet meanwhile must not lose the folder or Wi-Fi only, or
        // leave the download without its background work.
        val adding = app.scope.async(Dispatchers.Main) { started(app, app.io(add), folder, wifiOnly) }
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

    fun mediaSpec(using: JSONObject, title: String?, thumbnail: String?, live: Boolean, chosen: String) = JSONObject()
        .put("preset", chosen)
        .put("formatId", format ?: JSONObject.NULL)
        .put("container", using.optString("mediaContainer", "mp4"))
        .put("subs", subs ?: using.optBoolean("mediaSubs"))
        .put("subLangs", "en.*,en")
        .put("title", title ?: JSONObject.NULL)
        .put("thumbnail", thumbnail ?: JSONObject.NULL)
        .put("live", live)
        .toString()

    val res = (check as? Check.Media)?.res
    val show = shows(cls, check, wholePlaylist)
    val live = res?.optBoolean("live") == true
    val mediaQuality = settings.optString("mediaQuality", "best")
    val checksumOk = checksum.isBlank() || checkChecksum(checksum.trim()) != null
    val host = hostOf(url)

    /** Before the site has answered: the engine takes the closest the video has. */
    fun downloadNow() {
        val link = url.trim()
        val seen = preview
        val choice = preset
        start { engine ->
            val now = JSONObject(engine.settings())
            val chosen = choice ?: now.optString("mediaQuality", "best")
            val spec = mediaSpec(now, seen?.title, seen?.thumbnail, false, chosen)
            val json = headersJson(cookiesAllowed(request.headers, now))
            listOf(engine.addMedia(link, spec, json, null, request.source))
        }
    }

    fun download() {
        val link = url.trim()
        val json = headersJson(cookiesAllowed(request.headers, settings))
        val r = res ?: return
        when (r.getString("kind")) {
            "media" -> {
                val chosen = pickPreset(preset ?: mediaQuality, parseQualities(r))
                val spec = mediaSpec(
                    settings,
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
                val chosen = preset ?: mediaQuality
                val jobs = picked.sorted().map {
                    entries[it].getString("url") to
                        mediaSpec(settings, entries[it].optString("title"), null, false, chosen)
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

    fun wholePlaylistOf(playlistUrl: String) {
        wholePlaylist = true
        check = Check.Checking
        listing = scope.launch {
            check = try {
                val json = headersJson(cookiesAllowed(request.headers, settings))
                Check.Media(JSONObject(app.io { it.resolve(playlistUrl, json, true) })).also { pickAll(it) }
            } catch (e: FfiException.Failed) {
                Check.Bad(e.detail)
            }
        }
    }

    fun checkAgain() {
        whole = true
        retry++
    }

    val videoView = show in listOf(Show.INSTANT, Show.LOOKING_UP, Show.VIDEO, Show.PLAYLIST, Show.STREAM)
    val refused = show in listOf(Show.PROTECTED, Show.SIGN_IN, Show.UNSUPPORTED, Show.TOOLS_MISSING)
    // A video's sheet starts with its picture. The field stays while a link is typed into it.
    val field = editable && (request.url.isEmpty() || changing || !videoView)
    val focus = remember { FocusRequester() }
    val title = stringResource(
        when {
            live -> R.string.record_live
            videoView || refused -> R.string.video_title
            else -> R.string.add_title
        },
    )

    SheetBody(
        title,
        showTitle = !videoView,
        footer = {
            val failed = (check as? Check.Bad)?.message?.takeIf { show == Show.INSTANT }
            (error ?: failed)?.let { Note(it, palette.red) }
            // Down here with the message, so it is seen without scrolling past every quality.
            if (failed != null) TextLink(stringResource(R.string.check_again), ::checkAgain)
            if (show in listOf(Show.INSTANT, Show.FILE, Show.VIDEO, Show.PLAYLIST, Show.STREAM)) {
                FolderRow(dest) { dest = it }
            }
            val adding = stringResource(R.string.adding)

            @Composable
            fun main(text: String, enabled: Boolean, run: () -> Unit) = PrimaryButton(
                if (busy) adding else text,
                run,
                Modifier.fillMaxWidth(),
                enabled = enabled,
                big = true,
                busy = busy,
            )

            when (show) {
                Show.INSTANT -> {
                    val chosen = (preset ?: mediaQuality).takeIf { it in instantPresets(mediaQuality) } ?: "best"
                    main(downloadLabel(chosen), ready || check is Check.Bad, ::downloadNow)
                }
                Show.VIDEO -> {
                    val label = when {
                        live -> stringResource(R.string.record_live)
                        format != null -> stringResource(R.string.download)
                        else -> downloadLabel(pickPreset(preset ?: mediaQuality, parseQualities(res!!)))
                    }
                    main(label, true, ::download)
                }
                Show.STREAM -> {
                    val label = when {
                        live -> stringResource(R.string.record_live)
                        height != null -> stringResource(R.string.download_x, "${height}p")
                        else -> stringResource(R.string.download)
                    }
                    main(label, true, ::download)
                }
                Show.PLAYLIST -> main(
                    pluralStringResource(R.plurals.download_videos, picked.size, picked.size),
                    picked.isNotEmpty(),
                    ::download,
                )
                Show.FORM, Show.CHECKING, Show.FILE, Show.FAILED -> main(
                    stringResource(if (show == Show.FAILED) R.string.try_anyway else R.string.download),
                    linkKind(url) == LinkKind.WEB && checksumOk && show != Show.CHECKING,
                    ::addFile,
                )
                else -> QuietButton(stringResource(R.string.close), onClose, Modifier.fillMaxWidth(), height = 56.dp)
            }
        },
    ) {
        if (field) {
            block {
                Field(
                    url,
                    {
                        whole = isPaste(url, it)
                        url = it
                    },
                    stringResource(R.string.link),
                    Modifier.fillMaxWidth().focusRequester(focus),
                    singleLine = false,
                )
                // Opened with nothing to paste: ready to type.
                if (request.url.isEmpty()) LaunchedEffect(Unit) { if (url.isEmpty()) focus.requestFocus() }
            }
            if (clipHasText && url.isEmpty()) {
                block {
                    AssistChip(
                        onClick = ::paste,
                        label = { Text(stringResource(R.string.paste_link)) },
                        leadingIcon = { Icon(painterResource(R.drawable.ic_paste), null, Modifier.size(18.dp)) },
                    )
                }
            }
        } else if (!videoView && url.isNotEmpty()) {
            block { Note(url) }
        }
        if (url.isNotBlank() && linkKind(url) == LinkKind.NONE) block { Note(stringResource(R.string.invalid_link)) }

        when (show) {
            Show.FORM -> {}
            Show.CHECKING -> block { Busy(stringResource(R.string.checking)) }
            Show.LOOKING_UP -> {
                preview?.let { seen ->
                    block {
                        VideoHeader(seen.thumbnail != null, seen.thumbnail, seen.title ?: host, facts(seen.uploader, host))
                    }
                }
                block { Busy(stringResource(R.string.looking_up)) }
            }
            Show.INSTANT -> {
                val failed = check is Check.Bad
                // After a failed lookup nothing more is on its way, so nothing is left looking like it.
                block {
                    val name = preview?.title ?: host.takeIf { failed }
                    val picture = !failed || preview?.thumbnail != null
                    VideoHeader(picture, preview?.thumbnail, name, facts(preview?.uploader, host))
                }
                block {
                    val offered = instantPresets(mediaQuality)
                    val chosen = (preset ?: mediaQuality).takeIf { it in offered } ?: "best"
                    Column {
                        for (p in offered) {
                            ChoiceRow(chosen == p, presetName(p), { preset = p }) { if (!failed) SizeLoading(chosen == p) }
                        }
                    }
                }
                block { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
            }
            Show.FAILED -> {
                block { Text((check as Check.Bad).message, color = palette.red) }
                block { TextLink(stringResource(R.string.check_again), ::checkAgain) }
            }
            Show.FILE -> {
                val file = check as Check.File
                val info = file.info
                if (file.page) block { Text(stringResource(R.string.web_page), color = palette.amber) }
                block {
                    val ranges = info.optBoolean("ranges")
                    val size = if (info.isNull("size")) null else formatSize(info.getLong("size"))
                    val resume = stringResource(if (ranges) R.string.resumable else R.string.not_resumable)
                    Row(Modifier.padding(horizontal = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (ranges) {
                            Icon(painterResource(R.drawable.ic_check), null, Modifier.size(18.dp), tint = palette.blue)
                            Spacer(Modifier.width(8.dp))
                        }
                        Text(
                            if (size == null) resume else "$size, ${resume.replaceFirstChar { it.lowercase() }}",
                            color = palette.soft,
                        )
                    }
                }
                block { Field(name, { name = it }, stringResource(R.string.save_as)) }
                block { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
                block {
                    Field(
                        checksum,
                        { checksum = it },
                        stringResource(R.string.checksum_optional),
                        isError = !checksumOk,
                        supporting = stringResource(if (checksumOk) R.string.checksum_hint else R.string.checksum_bad),
                    )
                }
            }
            Show.PROTECTED -> block { Text(stringResource(R.string.protected_video), color = palette.red) }
            Show.SIGN_IN -> block { Text(stringResource(R.string.needs_sign_in), color = palette.amber) }
            Show.UNSUPPORTED -> block { Text(stringResource(R.string.unsupported), color = palette.amber) }
            Show.TOOLS_MISSING -> block { Text(stringResource(R.string.tools_missing), color = palette.red) }
            Show.STREAM -> {
                val r = res!!
                val heights = r.getJSONArray("heights").let { a -> (0 until a.length()).map { a.getInt(it) } }
                block {
                    val facts = listOfNotNull(
                        stringResource(R.string.stream_kind, r.getString("format").uppercase()),
                        if (r.isNull("duration")) null else formatDuration(r.getDouble("duration").toLong()),
                        if (live) stringResource(R.string.live) else null,
                        host,
                    ).joinToString(", ")
                    VideoHeader(
                        preview?.thumbnail != null,
                        preview?.thumbnail,
                        preview?.title ?: request.name ?: host,
                        facts,
                    )
                }
                block {
                    Column {
                        ChoiceRow(!audioOnly && height == null, stringResource(R.string.q_best_stream), {
                            audioOnly = false
                            height = null
                        })
                        for (h in heights) {
                            ChoiceRow(!audioOnly && height == h, "${h}p", { audioOnly = false; height = h })
                        }
                        if (r.optBoolean("hasAudioOnly")) {
                            ChoiceRow(audioOnly, stringResource(R.string.q_audio), {
                                audioOnly = true
                                height = null
                            })
                        }
                    }
                }
                block { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
            }
            Show.VIDEO -> videoChoices(
                r = res!!,
                preview = preview,
                host = host,
                chosen = pickPreset(preset ?: mediaQuality, parseQualities(res)),
                format = format,
                onPreset = { format = null; preset = it },
                onFormat = { format = it },
                subs = subs ?: settings.optBoolean("mediaSubs"),
                onSubs = { subs = it },
                moreFormats = moreFormats,
                onMoreFormats = { moreFormats = !moreFormats },
                onPlaylist = ::wholePlaylistOf,
                wifi = wifi,
                onWifi = { wifi = !wifi },
            )
            Show.PLAYLIST -> {
                val r = res!!
                val entries = r.getJSONArray("entries").objects()
                block {
                    val count = pluralStringResource(R.plurals.videos, entries.size, entries.size)
                    VideoHeader(preview?.thumbnail != null, preview?.thumbnail, r.optString("title").ifEmpty { host }, count)
                }
                block {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.quality), Modifier.weight(1f).padding(start = 14.dp))
                        val wanted = preset ?: mediaQuality
                        Picker(
                            wanted.takeIf { it in PLAYLIST_PRESETS } ?: "best",
                            PLAYLIST_PRESETS.map { it to presetName(it) },
                            { preset = it },
                        )
                    }
                }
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
                block { CheckRow(wifi, stringResource(R.string.wifi_only), { wifi = !wifi }) }
            }
        }
        if (request.pasted && videoView && !changing) {
            block { TextLink(stringResource(R.string.change_link), { changing = true }) }
        }
    }
}

/** A single video the site has answered about. */
private fun LazyListScope.videoChoices(
    r: JSONObject,
    preview: Preview?,
    host: String?,
    chosen: String,
    format: String?,
    onPreset: (String) -> Unit,
    onFormat: (String) -> Unit,
    subs: Boolean,
    onSubs: (Boolean) -> Unit,
    moreFormats: Boolean,
    onMoreFormats: () -> Unit,
    onPlaylist: (String) -> Unit,
    wifi: Boolean,
    onWifi: () -> Unit,
) {
    val qualities = parseQualities(r)
    val max = qualities.firstOrNull { it.preset == "best" }?.height ?: 0
    block {
        val thumbnail = if (r.isNull("thumbnail")) preview?.thumbnail else r.getString("thumbnail")
        VideoHeader(
            true,
            thumbnail,
            r.optString("title").ifEmpty { preview?.title ?: host },
            listOfNotNull(
                if (r.isNull("uploader")) preview?.uploader else r.getString("uploader"),
                if (r.isNull("duration")) null else formatDuration(r.getDouble("duration").toLong()),
                if (r.optBoolean("live")) stringResource(R.string.live) else null,
                host,
            ).joinToString(", "),
        )
    }
    block {
        Column {
            for (q in qualities) {
                val label = if (q.preset == "best" && max > 0) stringResource(R.string.q_best_at, max) else presetName(q.preset)
                ChoiceRow(format == null && chosen == q.preset, label, { onPreset(q.preset) }) {
                    q.size?.let { Note("≈ " + formatSize(it)) }
                }
            }
            if (qualities.any { it.size != null }) {
                Note(stringResource(R.string.sizes_reported), modifier = Modifier.padding(start = 14.dp, top = 8.dp))
            }
        }
    }
    val languages = r.getJSONArray("subtitles").strings()
    if (languages.isNotEmpty()) {
        block {
            CheckRow(subs, stringResource(R.string.include_subtitles, languages.take(4).joinToString()), { onSubs(!subs) })
        }
    }
    val formats = r.getJSONArray("formats").objects().filter { !it.isNull("vcodec") || !it.isNull("acodec") }.reversed()
    item { TextLink(stringResource(R.string.more_formats), onMoreFormats) }
    if (moreFormats) {
        items(formats.size) { i ->
            val f = formats[i]
            val id = f.getString("id")
            val label = listOf(
                if (f.isNull("height")) stringResource(R.string.audio) else "${f.getInt("height")}p",
                f.optString("ext"),
                f.optString("note"),
            ).filter { it.isNotEmpty() }.joinToString(", ")
            ChoiceRow(format == id, label, { onFormat(id) }) {
                if (!f.isNull("size")) Note(formatSize(f.getLong("size")))
            }
        }
    }
    if (!r.isNull("playlistUrl")) {
        item { TextLink(stringResource(R.string.whole_playlist), { onPlaylist(r.getString("playlistUrl")) }) }
    }
    block { CheckRow(wifi, stringResource(R.string.wifi_only), onWifi, Modifier.padding(top = 8.dp)) }
}

private fun facts(uploader: String?, host: String?) = listOfNotNull(uploader, host).joinToString(", ")

/** The picture, the title and who made it. No title yet: quiet bars where it will be. */
@Composable
private fun VideoHeader(picture: Boolean, thumbnail: String?, title: String?, facts: String) = Column {
    if (picture) {
        Thumbnail(thumbnail)
        Spacer(Modifier.height(14.dp))
    }
    if (title != null) {
        Text(
            title,
            Modifier.semantics { heading() },
            style = MaterialTheme.typography.headlineSmall,
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
        )
    } else {
        val label = stringResource(R.string.title_loading)
        Column(Modifier.semantics { contentDescription = label }.padding(vertical = 4.dp)) {
            for (part in listOf(0.9f, 0.55f)) {
                Box(
                    Modifier.padding(bottom = 6.dp).fillMaxWidth(part).height(16.dp)
                        .clip(RoundedCornerShape(8.dp)).background(palette.mist),
                )
            }
        }
    }
    // With no title the site's name stands in for it, and need not be said twice.
    if (facts.isNotEmpty() && facts != title) Text(facts, Modifier.padding(top = 2.dp), color = palette.soft)
}

/** Where a size will be, gently breathing while the site is asked. */
@Composable
private fun SizeLoading(onPicked: Boolean) {
    val label = stringResource(R.string.size_loading)
    val alpha = if (reducedMotion()) {
        null
    } else {
        rememberInfiniteTransition(label = "size").animateFloat(
            initialValue = 1f,
            targetValue = 0.35f,
            animationSpec = infiniteRepeatable(tween(700), RepeatMode.Reverse),
            label = "size",
        )
    }
    // The line colour is all but the same as a picked row's fill.
    val colour = if (onPicked) palette.blue.copy(alpha = 0.25f) else palette.line
    Box(
        Modifier.size(54.dp, 10.dp).graphicsLayer { this.alpha = alpha?.value ?: 1f }
            .clip(RoundedCornerShape(5.dp)).background(colour).semantics { contentDescription = label },
    )
}

/** "Download 1080p": the button says what will happen. */
@Composable
private fun downloadLabel(preset: String) = stringResource(
    R.string.download_x,
    when (preset) {
        "best" -> stringResource(R.string.short_best)
        "audioMp3" -> "MP3"
        "audioM4a" -> "M4A"
        else -> presetName(preset)
    },
)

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
