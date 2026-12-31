package com.downloadbuddy.android

import android.app.Service
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Keeps the process alive while there is work: a user-initiated data transfer job on Android 14+,
 * a dataSync foreground service before that (and when the job can't be scheduled).
 */
object Transfers {
    private const val USER_JOB = 1
    private const val PLAIN_JOB = 2

    /** Comes back when Wi-Fi or power does; nothing is hosted meanwhile. */
    const val WAIT_JOB = 3

    /** How many of our service and user-initiated jobs are running (ordinary jobs don't count). */
    @Volatile
    var hosted = 0

    @Synchronized
    fun ensure(context: Context) {
        if (hosted > 0) return
        val jobs = context.getSystemService(JobScheduler::class.java)
        if (Build.VERSION.SDK_INT >= 34) {
            // Scheduling over a pending job would restart it.
            if (jobs.getPendingJob(USER_JOB) != null) return
            // Only allowed while one of our screens is showing.
            if (schedule(context, jobs, USER_JOB)) return
        }
        try {
            ContextCompat.startForegroundService(context, Intent(context, TransferService::class.java))
        } catch (e: IllegalStateException) {
            // A job already waiting for Wi-Fi or power takes over by itself.
            if (jobs.getPendingJob(WAIT_JOB) != null) return
            // In the background without permission to: an ordinary job gets us some time.
            Log.i("buddy", "no foreground service from the background", e)
            if (jobs.getPendingJob(PLAIN_JOB) == null) schedule(context, jobs, PLAIN_JOB)
            (context.applicationContext as BuddyApp).notifications.tapToContinue()
        }
    }

    /** The Wi-Fi or charging settings changed: a waiting job still has the old conditions. */
    fun reschedule(context: Context) {
        if (hosted > 0) return
        val jobs = context.getSystemService(JobScheduler::class.java)
        jobs.cancel(USER_JOB)
        jobs.cancel(PLAIN_JOB)
        jobs.cancel(WAIT_JOB)
        if ((context.applicationContext as BuddyApp).repo.busy) ensure(context)
    }

    /** Everything left needs Wi-Fi or power: run again once that is there. */
    fun waitForConstraints(context: Context) {
        val jobs = context.getSystemService(JobScheduler::class.java)
        // A user-initiated job can only be asked for while we are on screen.
        if (!schedule(context, jobs, WAIT_JOB)) schedule(context, jobs, WAIT_JOB, userInitiated = false)
    }

    private fun schedule(context: Context, jobs: JobScheduler, id: Int, userInitiated: Boolean = id != PLAIN_JOB): Boolean {
        val app = context.applicationContext as BuddyApp
        val wifi = app.prefs.wifiOnly || (id == WAIT_JOB && app.prefs.autoPaused.isNotEmpty())
        val info = JobInfo.Builder(id, ComponentName(context, TransferJobService::class.java))
            .setRequiredNetworkType(if (wifi) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY)
            .setRequiresCharging(app.prefs.chargingOnly)
            // Also how downloads carry on after a reboot.
            .setPersisted(true)
        if (userInitiated && Build.VERSION.SDK_INT >= 34) {
            info.setUserInitiated(true)
                .setEstimatedNetworkBytes(JobInfo.NETWORK_BYTES_UNKNOWN.toLong(), JobInfo.NETWORK_BYTES_UNKNOWN.toLong())
        }
        return runCatching { jobs.schedule(info.build()) == JobScheduler.RESULT_SUCCESS }
            .onFailure { Log.w("buddy", "couldn't schedule the transfer job", it) }
            .getOrDefault(false)
    }

    /** Updates the summary notification once a second until nothing can move any more. */
    suspend fun watch(app: BuddyApp, tick: () -> Unit = {}) {
        app.io { } // waits for the engine
        var idle = 0
        // With nothing left at all, not even something waiting, the notification has nothing more to
        // say and would only sit next to "Downloaded" or the paused download's own.
        while (idle < if (app.repo.busy) 5 else 2) {
            delay(1000)
            idle = if (app.repo.active) 0 else idle + 1
            app.notifications.refresh()
            tick()
        }
    }
}

class TransferJobService : JobService() {
    private val running = HashMap<Int, Job>()
    private val hosting = HashSet<Int>()

    override fun onStartJob(params: JobParameters): Boolean {
        val app = application as BuddyApp
        // An ordinary job is stopped after some 10 minutes, so it doesn't count as hosting: the
        // service or a user-initiated job can still take over.
        var handOver = !(Build.VERSION.SDK_INT >= 34 && params.isUserInitiatedJob)
        if (!handOver) {
            hosting += params.jobId
            Transfers.hosted++
        }
        val handOn = {
            if (handOver && app.repo.active && Transfers.hosted == 0) {
                handOver = false
                // From the background, Android 12+ only lets the user bring the service back.
                if (Build.VERSION.SDK_INT < 31 || app.visible) Transfers.ensure(app)
                else app.notifications.tapToContinue()
            }
        }
        // Before Android 14 a job shows nothing, so every download keeps its own notification.
        if (Build.VERSION.SDK_INT >= 34) {
            // Posts at once, as a user-initiated job requires.
            app.notifications.host(params.jobId) {
                setNotification(params, Notifications.SUMMARY, it, JOB_END_NOTIFICATION_POLICY_REMOVE)
            }
        }
        handOn()
        running[params.jobId] = app.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
            Transfers.watch(app, handOn)
            ended(params.jobId)
            val held = app.repo.busy
            // The waiting job asks to run again itself: scheduling over it would stop it.
            val again = held && params.jobId == Transfers.WAIT_JOB
            if (held && !again) Transfers.waitForConstraints(app)
            jobFinished(params, again)
        }
        return true
    }

    private fun ended(id: Int) {
        running.remove(id)
        if (hosting.remove(id)) Transfers.hosted--
        (application as BuddyApp).notifications.release(id)
    }

    /** The network or charger went away: come back when it does. */
    override fun onStopJob(params: JobParameters): Boolean {
        running[params.jobId]?.cancel()
        ended(params.jobId)
        return true
    }
}

class TransferService : Service() {
    private var watching: Job? = null
    private var wake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val app = application as BuddyApp
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        try {
            ServiceCompat.startForeground(this, Notifications.SUMMARY, app.notifications.summary(), type)
        } catch (e: IllegalStateException) {
            Log.w("buddy", "foreground service refused", e)
            stopSelf()
            return START_NOT_STICKY
        }
        app.notifications.host(this) { app.notifications.show(Notifications.SUMMARY, it) }
        if (watching == null) {
            Transfers.hosted++
            // Keeps the CPU on with the screen off (a job does this by itself).
            wake = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "buddy:transfers")
                .apply { acquire(12 * 3600 * 1000L) }
            watching = app.scope.launch {
                Transfers.watch(app)
                if (app.repo.busy) Transfers.waitForConstraints(app)
                stopSelf()
            }
        }
        return START_STICKY
    }

    // Android 15 limits dataSync services to 6 hours a day.
    override fun onTimeout(startId: Int, fgsType: Int) {
        (application as BuddyApp).notifications.tapToContinue()
        stopSelf()
    }

    override fun onDestroy() {
        if (watching != null) Transfers.hosted--
        watching?.cancel()
        watching = null
        wake?.takeIf { it.isHeld }?.release()
        // Before the notification goes, or a change could post it again behind our back.
        (application as BuddyApp).notifications.release(this)
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    }
}
