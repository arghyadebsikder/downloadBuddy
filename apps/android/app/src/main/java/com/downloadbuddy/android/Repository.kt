package com.downloadbuddy.android

import com.downloadbuddy.android.ffi.EventListener
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** The downloads as the engine reports them; the screens watch `items`. */
class Repository(private val app: BuddyApp) : EventListener {
    private val map = LinkedHashMap<String, Download>()
    private val changed = Channel<Unit>(Channel.CONFLATED)
    val items = MutableStateFlow<List<Download>>(emptyList())

    /** The engine's list has arrived (until then an empty list means nothing). */
    val loaded = MutableStateFlow(false)

    /** Swiped away, but still undoable. */
    val hidden = MutableStateFlow<Set<String>>(emptySet())

    /** Files being moved to their folder: id to 0..1. */
    val publishing = MutableStateFlow<Map<String, Float>>(emptyMap())
    val notices = MutableSharedFlow<String>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    private val removals = HashMap<String, Job>()

    fun get(id: String): Download? = synchronized(map) { map[id] }
    fun all(): List<Download> = synchronized(map) { map.values.toList() }

    /** Something can move now, so the process has to be kept alive. */
    val active: Boolean
        get() = publishing.value.isNotEmpty() || all().any { it.busy && !it.held }

    /** Also counts what is only waiting for Wi-Fi or power. */
    val busy: Boolean
        get() = active || app.prefs.autoPaused.isNotEmpty() || all().any { it.busy }

    fun notice(message: String) {
        notices.tryEmit(message)
    }

    fun load(json: String) {
        for (o in JSONArray(json).objects()) {
            val d = download(o)
            val added = synchronized(map) { map.putIfAbsent(d.id, d) == null }
            if (added) react(null, d)
        }
        loaded.value = true
        refresh()
    }

    /** Pushes the list to the screens, at most twice a second. */
    suspend fun run() {
        for (tick in changed) {
            val list = sorted(all())
            items.value = list
            app.notifications.progress(list)
            delay(500)
        }
    }

    fun refresh() {
        changed.trySend(Unit)
    }

    // Called on the engine's event thread.
    override fun onEvent(`eventJson`: String) {
        val e = JSONObject(eventJson)
        when (e.getString("type")) {
            "added", "state" -> {
                val d = download(e.getJSONObject("data"))
                val old = synchronized(map) { map.put(d.id, d) }
                react(old, d)
            }
            "progress" -> synchronized(map) {
                for (p in e.getJSONArray("data").objects()) {
                    val id = p.getString("id")
                    map[id]?.let { map[id] = it.progressed(p) }
                }
            }
            "verify" -> synchronized(map) {
                val data = e.getJSONObject("data")
                val id = data.getString("id")
                map[id]?.let { map[id] = it.copy(verifyProgress = data.optDouble("progress").toFloat()) }
            }
            "removed" -> {
                val id = e.getJSONObject("data").getString("id")
                synchronized(map) { map.remove(id) }
                app.notifications.cancel(id)
                app.prefs.forget(id)
                app.prefs.pending = busy
            }
            "notice" -> notice(e.getJSONObject("data").getString("message"))
        }
        refresh()
    }

    private fun react(old: Download?, new: Download) {
        app.notifications.changed(old, new)
        // On load (no old state) this also retries a move the last run didn't finish.
        val finished = old == null || !old.done || old.seeding != null
        if (new.done && new.seeding == null && new.location == null && finished) {
            app.publisher.publish(new.id, justFinished = old != null)
        }
        val pending = busy
        app.prefs.pending = pending
        // Something started: make sure the process is kept alive for it.
        if (pending && new.busy && old?.busy != true) Transfers.ensure(app)
    }

    // ----- removing, with Undo -----

    /** Hides the download now and removes it (keeping finished files) unless undone. */
    fun removeLater(id: String) {
        hidden.update { it + id }
        synchronized(removals) {
            removals[id] = app.scope.launch {
                delay(5000)
                remove(listOf(id), false)
            }
        }
    }

    fun undoRemove(id: String) {
        synchronized(removals) { removals.remove(id)?.cancel() }
        hidden.update { it - id }
    }

    fun remove(ids: List<String>, deleteFiles: Boolean) {
        val gone = ids.mapNotNull { get(it) }
        app.scope.launch {
            // Finished files still in the app's folder (seeding, waiting their turn to be saved, or
            // that couldn't be): move them out before the entry goes, or nothing could reach them.
            val kept = if (deleteFiles) emptySet() else moveOut(gone.filter { it.done && it.location == null }.map { it.id })
            app.act { engine ->
                if (deleteFiles) gone.forEach { deletePublished(app, it) }
                engine.remove(ids - kept, deleteFiles)
                synchronized(removals) { ids.forEach { removals.remove(it) } }
            }
            hidden.update { it - kept }
        }
    }

    /** Stops seeding and publishes; returns the ids that couldn't be saved. */
    private suspend fun moveOut(ids: List<String>): Set<String> {
        if (ids.isEmpty()) return emptySet()
        app.io { it.stopSeeding(ids) }
        return ids.filterNot { app.publisher.publish(it, justFinished = false).await() }.toSet()
    }
}
