package com.downloadbuddy.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import com.downloadbuddy.android.ffi.firstUrl
import com.downloadbuddy.android.ui.BuddyTheme
import com.downloadbuddy.android.ui.SheetHost

/**
 * Shows a sheet over the app that shared something: a link, a magnet link, a .torrent file or a
 * `downloadbuddy://add?url=` link. Nothing is downloaded until Download is pressed.
 */
class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val first = parse(intent)
        if (first == null) {
            if (intent.data?.scheme == "downloadbuddy") {
                startActivity(Intent(this, MainActivity::class.java))
            } else {
                Toast.makeText(this, R.string.no_link_found, Toast.LENGTH_LONG).show()
            }
            finish()
            return
        }
        enableEdgeToEdge()
        setContent {
            BuddyTheme {
                var request by remember { mutableStateOf(first) }
                SheetHost(request, onSwitch = { request = it }, onClose = ::finish)
            }
        }
    }

    private fun parse(intent: Intent): Request? {
        // From the browser bridge: only a key, the request itself never leaves the process.
        intent.getStringExtra(EXTRA_REQUEST)?.let { return Requests.get(it) }
        val data = intent.data
        return when {
            intent.action == Intent.ACTION_SEND -> {
                val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
                    ?: intent.getStringExtra(Intent.EXTRA_SUBJECT)
                val stream = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                val url = text?.let { firstUrl(it) }
                when {
                    url != null -> request(url)
                    stream?.scheme == "content" && intent.type == "application/x-bittorrent" -> Request.Torrent(file = stream)
                    else -> null
                }
            }
            data == null -> null
            data.scheme == "magnet" -> data.toString().takeIf { linkKind(it) == LinkKind.MAGNET }?.let { request(it) }
            data.scheme == "downloadbuddy" -> buddyLink(data.toString())?.let { request(it) }
            data.scheme == "content" -> Request.Torrent(file = data)
            else -> null
        }
    }

    private fun request(url: String): Request = when (linkKind(url)) {
        LinkKind.MAGNET, LinkKind.TORRENT -> Request.Torrent(url = url)
        else -> Request.Link(url)
    }

    companion object {
        private const val EXTRA_REQUEST = "request"

        fun forRequest(context: Context, key: String): Intent =
            Intent(context, ShareActivity::class.java).putExtra(EXTRA_REQUEST, key)
    }
}
