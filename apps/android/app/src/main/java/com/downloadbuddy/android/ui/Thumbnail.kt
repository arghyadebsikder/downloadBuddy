package com.downloadbuddy.android.ui

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import com.downloadbuddy.android.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

private const val MAX_BYTES = 4 * 1024 * 1024
private const val MAX_WIDTH = 1200

private val cache = LruCache<String, ImageBitmap>(4)

/** The picture a video page names: https only, no cookies, and not more than we need. */
private fun load(address: String): ImageBitmap? {
    if (!address.startsWith("https://", ignoreCase = true)) return null
    val c = URL(address).openConnection() as HttpURLConnection
    try {
        c.connectTimeout = 5_000
        c.readTimeout = 5_000
        c.setRequestProperty("User-Agent", "DownloadBuddy")
        if (c.responseCode != 200) return null
        val out = ByteArrayOutputStream()
        c.inputStream.use { input ->
            val buffer = ByteArray(32 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                out.write(buffer, 0, n)
                if (out.size() > MAX_BYTES) return null
            }
        }
        val bytes = out.toByteArray()
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
        var sample = 1
        while (size.outWidth / sample > MAX_WIDTH) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
    } finally {
        c.disconnect()
    }
}

/** A video's picture at the top of its sheet; a quiet box until it is there, or if it never is. */
@Composable
fun Thumbnail(address: String?) {
    val image by produceState<ImageBitmap?>(null, address) {
        value = address?.let { cache.get(it) }
        if (address == null || value != null) return@produceState
        value = withContext(Dispatchers.IO) {
            try {
                load(address)?.also { cache.put(address, it) }
            } catch (e: IOException) {
                null
            } catch (e: IllegalArgumentException) {
                null
            }
        }
    }
    val shape = RoundedCornerShape(18.dp)
    Box(Modifier.fillMaxWidth().aspectRatio(358f / 190f).clip(shape).background(palette.mist), Alignment.Center) {
        val bitmap = image
        if (bitmap != null) {
            Image(bitmap, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Icon(painterResource(R.drawable.ic_video), null, Modifier.size(40.dp), tint = palette.soft)
        }
    }
}
