package com.downloadbuddy.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat

private const val CHANNEL_PROGRESS = "progress"
private const val CHANNEL_DONE = "done"
private const val CHANNEL_ALERT = "alert"

class Notifications(private val app: BuddyApp) {
    private val manager = app.getSystemService(NotificationManager::class.java)
    private var lastProgress = 0L

    /** The `when` of the service's or job's notification: one that stays put keeps its place. */
    private val since = System.currentTimeMillis()

    /** The service and jobs showing that notification, each with its way of posting it. */
    private val hosts = LinkedHashMap<Any, (Notification) -> Unit>()

    /** The download it stands for, which so has none of its own. */
    private var carriedId: String? = null

    init {
        manager.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_PROGRESS, app.getString(R.string.channel_progress), NotificationManager.IMPORTANCE_LOW),
                NotificationChannel(CHANNEL_DONE, app.getString(R.string.channel_done), NotificationManager.IMPORTANCE_DEFAULT),
                NotificationChannel(CHANNEL_ALERT, app.getString(R.string.channel_alert), NotificationManager.IMPORTANCE_HIGH),
            ),
        )
    }

    // Without the permission Android drops the call.
    @Synchronized
    fun show(id: Int, n: Notification) = manager.notify(id, n)

    @Synchronized
    fun cancel(download: String) {
        manager.cancel(download.hashCode())
        follow()
    }

    fun isShowing(tag: String) = manager.activeNotifications.any { it.id == tag.hashCode() }

    private fun builder(channel: String) = NotificationCompat.Builder(app, channel)
        .setSmallIcon(R.drawable.ic_notification)
        .setColor(app.getColor(R.color.accent))

    private fun openApp(details: String? = null): PendingIntent = PendingIntent.getActivity(
        app,
        details?.hashCode() ?: 0,
        Intent(app, MainActivity::class.java).putExtra(MainActivity.EXTRA_DETAILS, details)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun action(id: String, what: String): PendingIntent = PendingIntent.getBroadcast(
        app,
        (id + what).hashCode(),
        Intent(app, ActionReceiver::class.java).setAction(what).putExtra("id", id),
        PendingIntent.FLAG_IMMUTABLE,
    )

    private fun NotificationCompat.Builder.button(label: Int, id: String, what: String) =
        addAction(0, app.getString(label), action(id, what))

    /**
     * The service or a job shows the SUMMARY notification from now until `release`, posting it with
     * `post`. Only while one does can a download go without a notification of its own.
     */
    @Synchronized
    fun host(host: Any, post: (Notification) -> Unit) {
        hosts.remove(host)
        hosts[host] = post // the last one is posted with
        refresh()
    }

    /** `host` shows it no more. With none left, no download stays without its own. */
    @Synchronized
    fun release(host: Any) {
        hosts.remove(host)
        if (hosts.isEmpty()) carry(null, app.repo.all())
    }

    /** Brings the service's or job's notification, and whom it stands for, up to date. */
    @Synchronized
    fun refresh() {
        val post = hosts.values.lastOrNull() ?: return
        val items = app.repo.all()
        val one = stands(items)
        post(summary(items, one))
        carry(one?.id, items)
    }

    private fun stands(items: List<Download>) = carried(items, app.repo.publishing.value, carriedId)

    /**
     * At once, not within a second, when that notification should stand for another, or the one it
     * stands for has changed state (`id`).
     */
    private fun follow(id: String? = null) {
        if ((id != null && id == carriedId) || stands(app.repo.all())?.id != carriedId) refresh()
    }

    /** The service's or job's notification now stands for `id`; for none if null. */
    private fun carry(id: String?, items: List<Download>) {
        val before = carriedId
        if (id == before) return
        carriedId = id
        if (id != null) manager.cancel(id.hashCode())
        // The one before gets its own back if it is still going or paused; if not, changed() sees to it.
        items.find { it.id == before && (it.busy || it.state == "paused" || it.id in app.repo.publishing.value) }
            ?.let(::own)
    }

    /**
     * The one notification of the service or job: one download's (see `carried`), or else a line
     * about all of them. Not a group summary: Android would cancel the others (a paused one with its
     * Resume button) together with it.
     */
    fun summary(
        items: List<Download> = app.repo.all(),
        one: Download? = stands(items),
    ): Notification {
        val b = one?.let(::progressOf) ?: builder(CHANNEL_PROGRESS).setContentTitle(line(items))
            .setContentText(total(items)).setOngoing(true).setOnlyAlertOnce(true).setContentIntent(openApp())
        return b.setWhen(since).setShowWhen(false).setSortKey("0")
            // Android 12+ may hold a service's notification back for 10 seconds, and the download
            // it stands for has no other.
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    private fun line(items: List<Download>): String {
        val running = items.filter { it.running }
        return when {
            running.isNotEmpty() -> app.resources.getQuantityString(R.plurals.downloading, running.size, running.size)
            app.repo.publishing.value.isNotEmpty() -> app.getString(R.string.saving)
            items.any { it.seeding != null } -> app.getString(R.string.state_seeding)
            items.any { it.waitReason == "constraint" } -> app.getString(R.string.wait_constraint)
            items.any { it.waitReason == "network" } -> app.getString(R.string.wait_network)
            else -> app.getString(R.string.app_name)
        }
    }

    /** The line under "2 downloading": how fast they are together. */
    private fun total(items: List<Download>): String? {
        val running = items.filter { it.running }
        if (running.isEmpty()) return null
        return app.getString(R.string.total_speed, formatSpeed(running.sumOf { it.speed }))
    }

    /** One download: how far it is, and its buttons. */
    private fun progressOf(d: Download): NotificationCompat.Builder {
        val b = builder(CHANNEL_PROGRESS).setContentTitle(d.name).setOnlyAlertOnce(true)
            .setContentIntent(openApp(d.id))
            // Posted every second: without a fixed time and key Android keeps re-ordering them.
            .setWhen(d.createdAt * 1000).setShowWhen(false)
            .setSortKey("${Long.MAX_VALUE - d.createdAt} ${d.id}") // newest first, like `when`
        val saved = app.repo.publishing.value[d.id]
        if (saved != null) {
            return b.setContentText(app.getString(R.string.saving)).setOngoing(true)
                .setProgress(100, (saved * 100).toInt(), false)
        }
        val seeding = d.seeding
        if (seeding != null) {
            return b.setContentText(app.getString(R.string.row_seeding, seeding.ratio, formatSpeed(seeding.upSpeed)))
                .setOngoing(true).button(R.string.stop_seeding, d.id, ActionReceiver.STOP_SEEDING)
        }
        val percent = percent(d.downloaded, d.size)
        b.setContentText(progressText(app, d))
        if (d.state == "paused") {
            b.button(R.string.resume, d.id, ActionReceiver.RESUME)
        } else {
            b.setOngoing(true).setProgress(100, percent ?: 0, percent == null || d.state != "downloading")
                .button(R.string.pause, d.id, ActionReceiver.PAUSE)
        }
        return b.button(R.string.cancel, d.id, ActionReceiver.CANCEL)
    }

    /** The download's own notification, unless the service's or job's one stands for it. */
    private fun own(d: Download) {
        if (d.id != carriedId) show(d.id.hashCode(), progressOf(d).setSilent(true).build())
    }

    /** A download changed state. `old` is null for what was already there at start. */
    @Synchronized
    fun changed(old: Download?, new: Download) {
        // One that has just finished is about to be saved: moving on before that would take
        // another download's notification away only to bring it straight back.
        if (!new.done) follow(new.id)
        val id = new.id.hashCode()
        when {
            new.seeding != null -> {
                if (old != null && !old.done) finished(new, tag = new.id + "done")
                own(new)
            }
            new.done -> if (old?.seeding != null) cancel(new.id)
            new.state == "failed" || new.state == "linkExpired" -> if (old != null && old.state != new.state) {
                val b = builder(CHANNEL_DONE).setContentTitle(new.name).setAutoCancel(true).setContentIntent(openApp(new.id))
                    .setContentText(new.errorMessage ?: app.getString(R.string.state_failed))
                    .setStyle(NotificationCompat.BigTextStyle().bigText(new.errorMessage))
                if (new.state == "failed") b.button(R.string.retry, new.id, ActionReceiver.RESUME)
                show(id, b.build())
            }
            new.state == "paused" -> if (old?.busy == true) own(new)
            new.busy -> own(new)
        }
    }

    /** Once a second at most: the running downloads' bars. */
    @Synchronized
    fun progress(items: List<Download>) {
        val now = System.currentTimeMillis()
        if (now - lastProgress < 1000) return
        lastProgress = now
        // Looked up again: the list can be a moment old, and one paused or removed since must not
        // get its running notification back.
        items.mapNotNull { app.repo.get(it.id) }.filter { it.running || it.seeding != null }.forEach(::own)
    }

    /** "Downloaded x": tap opens it. */
    fun finished(d: Download, tag: String = d.id) {
        val b = builder(CHANNEL_DONE).setContentTitle(app.getString(R.string.downloaded, d.name)).setAutoCancel(true)
        val uri = if (d.seeding == null && app.prefs.saved(d.id).size <= 1) fileUri(app, d) else null
        if (uri == null) {
            b.setContentIntent(openApp(d.id))
        } else {
            val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            b.setContentIntent(PendingIntent.getActivity(app, d.id.hashCode(), openIntent(app, uri, d.name), flags))
            val share = shareIntent(app, listOf(uri), d.name)
            b.addAction(0, app.getString(R.string.share), PendingIntent.getActivity(app, d.id.hashCode() + 1, share, flags))
        }
        show(tag.hashCode(), b.build())
    }

    /** `d` is being moved to its folder; how far is in the publishing map. */
    @Synchronized
    fun saving(d: Download) {
        follow()
        // Not for one removed meanwhile: if the copy then failed, nothing would take it down.
        if (app.repo.get(d.id) != null) own(d)
    }

    fun saveFailed(d: Download) = show(
        d.id.hashCode(),
        builder(CHANNEL_DONE).setContentTitle(d.name).setContentText(app.getString(R.string.save_failed))
            .setAutoCancel(true).setContentIntent(openApp(d.id)).build(),
    )

    fun tapToContinue() = show(
        TAP,
        builder(CHANNEL_ALERT).setContentTitle(app.getString(R.string.tap_continue_title))
            .setContentText(app.getString(R.string.tap_continue_text)).setAutoCancel(true).setContentIntent(openApp()).build(),
    )

    /** The browser asked for something while the app wasn't showing. */
    fun browserRequest(key: String, what: String) = show(
        key.hashCode(),
        builder(CHANNEL_ALERT).setContentTitle(app.getString(R.string.browser_request)).setContentText(what).setAutoCancel(true)
            .setContentIntent(
                PendingIntent.getActivity(
                    app, key.hashCode(), ShareActivity.forRequest(app, key),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            ).build(),
    )

    companion object {
        const val SUMMARY = 1
        const val TAP = 2
    }
}

private fun Download.moves(publishing: Map<String, Float>) = running || seeding != null || id in publishing

/**
 * The download the service's or job's notification stands for: the only one that is running,
 * seeding or being saved; when none is, the only one queued or waiting. Null when several are.
 *
 * With nothing left to do that notification goes within seconds. Until then it stays with the one it
 * showed (`last`) if that was paused, or there would be two: an empty one and the paused one's.
 */
fun carried(items: List<Download>, publishing: Map<String, Float>, last: String? = null): Download? {
    val moving = items.filter { it.moves(publishing) }
    return when {
        moving.isNotEmpty() -> moving.singleOrNull()
        items.any { it.busy } -> items.singleOrNull { it.busy }
        else -> items.find { it.id == last && it.state == "paused" }
    }
}

/** "58%, 6.1 MB/s, 1 min 3 s left", or what it is waiting for. */
fun progressText(context: Context, d: Download): String {
    val percent = percent(d.downloaded, d.size)
    val done = percent?.let { "$it%" } ?: formatSize(d.downloaded)
    return when (d.state) {
        "downloading" -> listOfNotNull(
            done,
            d.stage ?: formatSpeed(d.speed),
            d.etaSecs?.takeIf { d.stage == null }?.let { context.getString(R.string.time_left, formatEta(it)) },
        ).joinToString(", ")
        "probing" -> context.getString(R.string.state_probing)
        "verifying" -> context.getString(R.string.state_verifying) +
            (d.verifyProgress?.let { " ${(it * 100).toInt()}%" } ?: "")
        "queued" -> context.getString(R.string.state_queued)
        "waiting" -> context.getString(
            when (d.waitReason) {
                "network" -> R.string.wait_network
                "diskSpace" -> R.string.wait_disk
                "constraint" -> R.string.wait_constraint
                else -> R.string.state_waiting
            },
        )
        "paused" -> "${context.getString(R.string.state_paused)}, $done"
        "linkExpired" -> context.getString(R.string.state_link_expired)
        "failed" -> d.errorMessage ?: context.getString(R.string.state_failed)
        else -> context.getString(R.string.state_done) + (d.size?.let { ", ${formatSize(it)}" } ?: "")
    }
}

/** The buttons on notifications. */
class ActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as BuddyApp
        val id = intent.getStringExtra("id") ?: return
        val result = goAsync()
        // Pressing a button is what allows starting the service from here.
        if (intent.action == RESUME) Transfers.ensure(app)
        app.act { engine ->
            when (intent.action) {
                PAUSE -> engine.pause(listOf(id))
                RESUME -> engine.resume(listOf(id))
                CANCEL -> engine.remove(listOf(id), true)
                STOP_SEEDING -> engine.stopSeeding(listOf(id))
            }
        }.invokeOnCompletion { result.finish() }
    }

    companion object {
        const val PAUSE = "pause"
        const val RESUME = "resume"
        const val CANCEL = "cancel"
        const val STOP_SEEDING = "stopSeeding"
    }
}
