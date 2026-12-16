package com.downloadbuddy.android

import android.content.Context

/** Lets the engine check HTTPS certificates against Android's own trust store (torrent trackers). */
object NativeTls {
    init {
        System.loadLibrary("buddy_ffi")
    }

    external fun init(context: Context)
}
