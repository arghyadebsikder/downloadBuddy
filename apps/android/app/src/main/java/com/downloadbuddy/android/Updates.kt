package com.downloadbuddy.android

import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

private const val LATEST = "https://api.github.com/repos/arghyadebsikder/downloadBuddy/releases/latest"
private const val DAY = 24 * 3600 * 1000L

data class UpdateState(
    val release: Release? = null,
    val checking: Boolean = false,
    /** Downloading the APK, 0 to 100. */
    val percent: Int? = null,
    /** The APK is here and only needs installing. */
    val ready: Boolean = false,
    val upToDate: Boolean = false,
    val error: String? = null,
    /** "Later" was pressed for this version. */
    val later: String? = null,
)

/**
 * Updating the app from its GitHub releases. Android itself only installs an APK over this one
 * when it is signed with the same key, so nobody else's file can take the app's place.
 */
class Updates(private val app: BuddyApp) {
    private val mutable = MutableStateFlow(UpdateState())
    val state = mutable.asStateFlow()

    private val dir get() = File(app.cacheDir, "updates")

    private fun set(change: (UpdateState) -> UpdateState) {
        synchronized(mutable) { mutable.value = change(mutable.value) }
    }

    /** The automatic look: once a day, when the setting is on. Says nothing when it can't look. */
    fun checkIfDue() {
        if (BuildConfig.DEBUG || mutable.value.release != null) return
        if (System.currentTimeMillis() - app.prefs.updateChecked < DAY) return
        app.scope.launch(Dispatchers.IO) {
            val on = app.io { JSONObject(it.settings()).optBoolean("checkUpdates", true) }
            if (on) check(silently = true)
        }
    }

    fun check(silently: Boolean = false) {
        if (mutable.value.checking || mutable.value.percent != null) return
        set { it.copy(checking = true, error = null, upToDate = false) }
        app.scope.launch(Dispatchers.IO) {
            try {
                val found = latest()
                // Only "nothing new" waits a day: an update that was found is offered again
                // the next time the app is started.
                if (found == null) app.prefs.updateChecked = System.currentTimeMillis()
                set { it.copy(checking = false, release = found, ready = false, upToDate = found == null) }
            } catch (e: Exception) {
                Log.w("buddy", "update check", e)
                val said = if (silently) null else app.getString(R.string.app_update_check_failed, e.message ?: "")
                set { it.copy(checking = false, error = said) }
            }
        }
    }

    fun later() = set { it.copy(later = it.release?.version) }

    private fun latest(): Release? {
        val c = open(LATEST)
        try {
            c.setRequestProperty("Accept", "application/vnd.github+json")
            if (c.responseCode == HttpURLConnection.HTTP_NOT_FOUND) return null // nothing released yet
            if (c.responseCode != HttpURLConnection.HTTP_OK) throw IOException("GitHub: ${c.responseCode}")
            return newerRelease(c.inputStream.bufferedReader().use { it.readText() }, BuildConfig.VERSION_NAME)
        } finally {
            c.disconnect()
        }
    }

    private fun open(url: String) = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 30_000
        readTimeout = 60_000
        setRequestProperty("User-Agent", "DownloadBuddy/${BuildConfig.VERSION_NAME}")
    }

    /** Downloads the APK if it isn't here yet, then hands it to Android's installer. */
    fun install() {
        val release = mutable.value.release ?: return
        if (mutable.value.percent != null) return
        set { it.copy(percent = 0, error = null) }
        app.scope.launch(Dispatchers.IO) {
            try {
                val file = File(dir, "download-buddy-${release.version}.apk")
                if (!file.isFile) fetch(release, file)
                verify(file)
                set { it.copy(percent = null, ready = true) }
                // Android lets only an app that is on screen open another; else the button stays.
                if (app.visible) start(file)
            } catch (e: Exception) {
                Log.w("buddy", "update", e)
                set { it.copy(percent = null, ready = false, error = app.getString(R.string.app_update_failed, e.message ?: "")) }
            }
        }
    }

    /** Continues where an earlier try stopped. */
    private fun fetch(release: Release, file: File) {
        dir.mkdirs()
        // Files of other versions are of no use any more.
        dir.listFiles()?.filterNot { it.name.startsWith(file.name) }?.forEach { it.delete() }
        val part = File(dir, "${file.name}.part")
        val have = part.length().takeIf { it < release.size } ?: 0L
        if (part.length() != release.size) {
            val c = open(release.url)
            try {
                if (have > 0) c.setRequestProperty("Range", "bytes=$have-")
                val code = c.responseCode
                if (code != HttpURLConnection.HTTP_OK && code != HttpURLConnection.HTTP_PARTIAL) {
                    throw IOException("GitHub: $code")
                }
                val resumed = code == HttpURLConnection.HTTP_PARTIAL
                var done = if (resumed) have else 0L
                c.inputStream.use { from ->
                    java.io.FileOutputStream(part, resumed).use { to ->
                        val buffer = ByteArray(1 shl 16)
                        while (true) {
                            val n = from.read(buffer)
                            if (n < 0) break
                            to.write(buffer, 0, n)
                            done += n
                            val percent = (done * 100 / release.size.coerceAtLeast(1)).toInt().coerceAtMost(100)
                            if (percent != mutable.value.percent) set { it.copy(percent = percent) }
                        }
                    }
                }
            } finally {
                c.disconnect()
            }
        }
        if (part.length() != release.size) throw IOException(app.getString(R.string.app_update_incomplete))
        if (release.sha256 != null && !sha256(part).equals(release.sha256, ignoreCase = true)) {
            part.delete()
            throw IOException(app.getString(R.string.app_update_damaged))
        }
        if (!part.renameTo(file)) throw IOException(app.getString(R.string.app_update_damaged))
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { from ->
            val buffer = ByteArray(1 shl 16)
            while (true) {
                val n = from.read(buffer)
                if (n < 0) break
                digest.update(buffer, 0, n)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    /** It must be this app, and a higher version code, or Android would refuse it without saying why. */
    @Suppress("DEPRECATION")
    private fun verify(file: File) {
        val info = app.packageManager.getPackageArchiveInfo(file.path, 0)
        val code = info?.let { if (Build.VERSION.SDK_INT >= 28) it.longVersionCode else it.versionCode.toLong() }
        if (info == null || info.packageName != app.packageName || code!! <= BuildConfig.VERSION_CODE) {
            file.delete()
            throw IOException(app.getString(R.string.app_update_wrong))
        }
    }

    private fun start(file: File) {
        val uri = FileProvider.getUriForFile(app, "${app.packageName}.files", file)
        app.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
