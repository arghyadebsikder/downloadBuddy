package com.downloadbuddy.android

import android.app.Activity
import android.app.Application
import android.net.ConnectivityManager
import android.os.Bundle
import android.os.Environment
import android.util.Log
import com.downloadbuddy.android.ffi.BuddyEngine
import com.downloadbuddy.android.ffi.EngineInit
import com.downloadbuddy.android.ffi.FfiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** Holds the one engine and everything that lives as long as the process. */
class BuddyApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    lateinit var prefs: Prefs
    lateinit var notifications: Notifications
    lateinit var repo: Repository
    lateinit var publisher: Publisher
    lateinit var constraints: Constraints
    lateinit var updates: Updates
    var gateway: Gateway? = null
    private lateinit var engine: Deferred<BuddyEngine>

    /** Why the browser bridge isn't listening, if it isn't. */
    var bridgeError: String? = null

    private var started = 0

    /** One of our screens is showing: only then may we open another. */
    val visible get() = started > 0

    val downloadDir: File
        get() = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: File(filesDir, "downloads")

    override fun onCreate() {
        super.onCreate()
        NativeTls.init(this) // before the engine does any HTTPS
        prefs = Prefs(this)
        notifications = Notifications(this)
        repo = Repository(this)
        publisher = Publisher(this)
        constraints = Constraints(this)
        updates = Updates(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) {
                started++
            }

            override fun onActivityStopped(activity: Activity) {
                started--
            }

            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
        engine = scope.async(Dispatchers.IO) { createEngine() }
        scope.launch {
            engine.await()
            repo.run()
        }
        ScheduleReceiver.arm(this, onlyIfNone = true)
    }

    private fun createEngine(): BuddyEngine {
        gateway = Gateway.create(this)
        val connectivity = getSystemService(ConnectivityManager::class.java)
        val created = BuddyEngine(
            EngineInit(
                dataDir = File(filesDir, "engine").path,
                downloadDir = downloadDir.path,
                cacheDir = cacheDir.path,
                ffmpegPath = gateway?.let { Gateway.ffmpegPath(this) },
                ffmpegLibPath = gateway?.let { Gateway.ffmpegLibPath(this) },
                // In force before anything is scheduled, so nothing runs on a network it shouldn't.
                hold = constraints.initialHold(connectivity),
            ),
            repo,
            gateway,
        )
        constraints.start(created, connectivity)
        repo.load(created.list())
        startBridge(created)
        scope.launch(Dispatchers.IO) { updateYtdlpIfDue(created) }
        return created
    }

    /** Also retried from the Pairing screen: the port may have come free. */
    fun startBridge(engine: BuddyEngine) {
        bridgeError = try {
            engine.startBridge(BridgeUi(this))
            null
        } catch (e: FfiException.Failed) {
            e.detail
        }
    }

    private fun updateYtdlpIfDue(e: BuddyEngine) {
        val week = 7 * 24 * 3600 * 1000L
        val auto = org.json.JSONObject(e.settings()).optBoolean("ytdlpAutoUpdate", true)
        if (!auto || System.currentTimeMillis() - prefs.ytdlpChecked < week || !constraints.online) return
        runCatching { gateway?.update() }
            .onSuccess { prefs.ytdlpChecked = System.currentTimeMillis() }
            .onFailure { Log.w("buddy", "yt-dlp update", it) }
    }

    /** Runs `block` with the engine on a background thread. */
    suspend fun <T> io(block: (BuddyEngine) -> T): T = withContext(Dispatchers.IO) { block(engine.await()) }

    /** For buttons and receivers that don't wait for the result. */
    fun act(block: (BuddyEngine) -> Unit) = scope.launch {
        try {
            io(block)
        } catch (e: FfiException.Failed) {
            repo.notice(e.detail)
        }
    }
}
