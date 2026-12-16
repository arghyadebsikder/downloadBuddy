package com.downloadbuddy.android

import android.content.Context
import android.os.Process
import android.system.Os
import android.system.OsConstants
import android.util.Log
import com.downloadbuddy.android.ffi.FfiException
import com.downloadbuddy.android.ffi.LineSink
import com.downloadbuddy.android.ffi.MediaExit
import com.downloadbuddy.android.ffi.MediaGateway
import com.yausername.ffmpeg.FFmpeg
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read

/** yt-dlp for the engine, run by youtubedl-android (which adds QuickJS and FFmpeg itself). */
class Gateway(private val context: Context) : MediaGateway {
    /** Runs share it; an update, which replaces yt-dlp, needs it alone. */
    private val lock = ReentrantReadWriteLock()

    /** Arguments of the runs going on, to find their processes again. */
    private val running = ConcurrentHashMap<String, List<String>>()

    private fun request(args: List<String>) = YoutubeDLRequest(emptyList<String>()).addCommands(args)

    override fun info(`processId`: String, `args`: List<String>): String = lock.read {
        running[processId] = args
        try {
            YoutubeDL.getInstance().execute(request(args), processId).out
        } catch (e: Exception) {
            // The message is yt-dlp's stderr: the engine reads it to explain the failure.
            throw FfiException.Failed("E_OTHER", e.message ?: "yt-dlp was stopped")
        } finally {
            running.remove(processId)
        }
    }

    override fun download(`processId`: String, `args`: List<String>, `sink`: LineSink): MediaExit = lock.read {
        sink.use { out ->
            running[processId] = args
            try {
                YoutubeDL.getInstance().execute(request(args), processId) { _, _, line -> out.line(line) }
                MediaExit(0, "")
            } catch (e: YoutubeDL.CanceledException) {
                MediaExit(143, "cancelled")
            } catch (e: Exception) {
                MediaExit(1, e.message.orEmpty().takeLast(4000))
            } finally {
                running.remove(processId)
            }
        }
    }

    // The library's own kill only reaches Python: the FFmpeg it started (live recordings) would
    // carry on unseen, so its processes are found and killed here.
    override fun cancel(`processId`: String) {
        val python = running[processId]?.let { runCatching { kill(it) }.getOrNull() }
        runCatching { YoutubeDL.getInstance().destroyProcessById(processId) }
        python?.let { Process.killProcess(it) }
    }

    /** Freezes the yt-dlp run with these arguments, kills all it started and returns its pid. */
    private fun kill(args: List<String>): Int? {
        val parents = File("/proc").list().orEmpty().mapNotNull { it.toIntOrNull() }.mapNotNull { pid ->
            // "pid (name) state ppid ..."
            runCatching { pid to File("/proc/$pid/stat").readText().substringAfterLast(") ").split(' ')[1].toInt() }.getOrNull()
        }.toMap()
        val python = parents.keys.firstOrNull { pid ->
            parents[pid] == Process.myPid() &&
                runCatching { File("/proc/$pid/cmdline").readText().split('\u0000').containsAll(args) }.getOrDefault(false)
        } ?: return null
        Os.kill(python, OsConstants.SIGSTOP) // so it can't start another meanwhile
        var found = listOf(python)
        while (found.isNotEmpty()) {
            found = parents.filterValues { it in found }.keys.toList()
            found.forEach { Process.killProcess(it) }
        }
        return python
    }

    fun version(): String? = runCatching { YoutubeDL.getInstance().versionName(context) }.getOrNull()

    /** True when a new yt-dlp was installed, false when current; throws when it can't check. */
    fun update(): Boolean {
        check(lock.writeLock().tryLock()) { context.getString(R.string.update_busy) }
        try {
            val status = YoutubeDL.getInstance().updateYoutubeDL(context, YoutubeDL.UpdateChannel.STABLE)
            return status == YoutubeDL.UpdateStatus.DONE
        } finally {
            lock.writeLock().unlock()
        }
    }

    companion object {
        /** Unpacks Python and FFmpeg (slow on the first start). Call off the main thread. */
        fun create(context: Context): Gateway? = runCatching {
            dropStaleYtdlp(context)
            YoutubeDL.getInstance().init(context)
            FFmpeg.getInstance().init(context)
            Gateway(context)
        }.onFailure { Log.e("buddy", "yt-dlp is not available", it) }.getOrNull()

        // The library keeps the first yt-dlp it unpacked. After an app update, unpack the newer
        // one the new app carries.
        private fun dropStaleYtdlp(context: Context) {
            val prefs = context.getSharedPreferences("bundled", Context.MODE_PRIVATE)
            val installed = context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime
            if (prefs.getLong("ytdlp", 0) == installed) return
            File(context.noBackupFilesDir, "youtubedl-android/yt-dlp").deleteRecursively()
            prefs.edit().putLong("ytdlp", installed).apply()
        }

        // Where the library keeps FFmpeg (the engine joins stream tracks with it).
        fun ffmpegPath(context: Context) = File(context.applicationInfo.nativeLibraryDir, "libffmpeg.so").path

        fun ffmpegLibPath(context: Context): String {
            val packages = File(context.noBackupFilesDir, "youtubedl-android/packages")
            return listOf("ffmpeg", "python").joinToString(":") { File(packages, "$it/usr/lib").path }
        }
    }
}
