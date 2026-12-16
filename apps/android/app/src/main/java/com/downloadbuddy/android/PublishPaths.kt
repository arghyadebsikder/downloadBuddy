package com.downloadbuddy.android

import java.io.File

/** Naming rules for moving a finished file out of the app's folder. */
object PublishPaths {
    const val FOLDER = "DownloadBuddy"

    /** `dir` below the engine's download folder, as path segments (category folders and such). */
    fun segments(downloadDir: String, dir: String): List<String> {
        val base = downloadDir.trimEnd('/')
        if (!dir.startsWith("$base/")) return emptyList()
        return dir.removePrefix("$base/").split('/').filter { it.isNotEmpty() && it != "." && it != ".." }
    }

    /** MediaStore's RELATIVE_PATH for those segments. */
    fun mediaStorePath(segments: List<String>): String =
        (listOf("Download", FOLDER) + segments).joinToString("/", postfix = "/")

    /** The files of a finished folder; `picked` leaves out what a torrent wrote into the others. */
    fun picked(root: File, picked: Set<String>?): Sequence<File> =
        root.walkTopDown().filter { it.isFile && (picked == null || it.relativeTo(root).invariantSeparatorsPath in picked) }

    fun extension(name: String): String = name.substringAfterLast('.', "").lowercase()

    private val SUBTITLES = setOf("vtt", "srt", "ass", "lrc")

    /** Subtitles yt-dlp left next to a video: "clip.en.vtt" for "clip.mp4". */
    fun isSidecar(fileName: String, other: String): Boolean {
        val stem = fileName.substringBeforeLast('.')
        return other != fileName && other.startsWith("$stem.") && extension(other) in SUBTITLES
    }
}
