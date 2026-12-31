package com.downloadbuddy.android

import android.app.AlarmManager
import android.app.PendingIntent
import android.app.job.JobScheduler
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId

/** After a reboot or an update: carry on downloading (BuddyApp.onCreate has set the alarm again). */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as BuddyApp
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        // The installer that was downloaded has done its work.
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) java.io.File(app.cacheDir, "updates").deleteRecursively()
        if (!app.prefs.pending) return
        // Android 14+ brings back our persisted job by itself, and Android 15 won't let a dataSync
        // service start from here; before that the service may.
        if (Build.VERSION.SDK_INT < 34) {
            Transfers.ensure(app)
        } else if (app.getSystemService(JobScheduler::class.java).allPendingJobs.isEmpty()) {
            app.notifications.tapToContinue()
        }
    }
}

/** The queue schedule. Also re-armed when the clock or time zone changes. */
class ScheduleReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as BuddyApp
        val planned = intent.getLongExtra(AT, 0)
        if (planned == 0L) { // the clock or time zone changed
            arm(app)
            return
        }
        val zone = ZoneId.systemDefault()
        val at = LocalDateTime.ofInstant(Instant.ofEpochMilli(planned), zone)
        // Everything from the planned time until now, in case the alarm came late.
        val due = Schedules.due(app.prefs.rules, at.minusSeconds(1), maxOf(at, LocalDateTime.now(zone)))
        arm(app)
        if (due.isEmpty()) return
        val result = goAsync()
        app.act { engine ->
            due.forEach { engine.runSchedule(it.start, "nothing") }
            if (due.last().start) Transfers.ensure(app)
        }.invokeOnCompletion { result.finish() }
    }

    companion object {
        private const val AT = "at"

        /**
         * One alarm, for whatever comes next. `onlyIfNone`: at app start an alarm that is due but
         * not delivered yet must not be replaced by the one after it.
         */
        fun arm(context: Context, onlyIfNone: Boolean = false) {
            val app = context.applicationContext as BuddyApp
            val alarms = app.getSystemService(AlarmManager::class.java)
            val intent = Intent(app, ScheduleReceiver::class.java)
            val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            // Alarms and their PendingIntents go together on reboot, update and force stop.
            val none = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_NO_CREATE
            if (onlyIfNone && PendingIntent.getBroadcast(app, 0, intent, none) != null) return
            val next = Schedules.next(app.prefs.rules, LocalDateTime.now())
            if (next == null) {
                alarms.cancel(PendingIntent.getBroadcast(app, 0, intent, flags))
                return
            }
            val millis = next.atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
            // Inexact: a few minutes late is fine and needs no permission.
            alarms.setAndAllowWhileIdle(
                AlarmManager.RTC_WAKEUP,
                millis,
                PendingIntent.getBroadcast(app, 0, intent.putExtra(AT, millis), flags),
            )
        }
    }
}
