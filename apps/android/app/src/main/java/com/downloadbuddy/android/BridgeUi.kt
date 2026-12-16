package com.downloadbuddy.android

import android.content.Intent
import com.downloadbuddy.android.ffi.BridgeHooks
import org.json.JSONObject

/** Acts on what the paired browser asks, on screen or through a notification. */
class BridgeUi(private val app: BuddyApp) : BridgeHooks {
    private fun present(request: Request) {
        val key = Requests.put(request)
        if (app.visible) {
            app.startActivity(ShareActivity.forRequest(app, key).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } else {
            app.notifications.browserRequest(key, request.describe()) // Android won't let us pop up over the browser
        }
    }

    private fun JSONObject.text(k: String) = if (isNull(k)) null else optString(k).ifEmpty { null }

    private fun headers(c: JSONObject) = headersOf(c.text("cookies"), c.text("referrer"), c.text("userAgent"))

    private fun link(json: String): Request {
        val c = JSONObject(json)
        val url = c.getString("url")
        val name = c.text("fileName")
        val kind = linkKind(url)
        val torrent = c.text("mime")?.startsWith("application/x-bittorrent") == true ||
            name?.endsWith(".torrent", ignoreCase = true) == true ||
            kind == LinkKind.MAGNET || kind == LinkKind.TORRENT
        return if (torrent) Request.Torrent(url = url, headers = headers(c))
        else Request.Link(url, headers(c), name, c.text("browser"))
    }

    override fun openApp(`view`: String?) {
        if (app.visible) {
            app.startActivity(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } else {
            app.notifications.tapToContinue()
        }
    }

    override fun openAdd(`ctxJson`: String) = present(link(ctxJson))

    override fun openMedia(`ctxJson`: String) = present(link(ctxJson))

    override fun selectLinks(`batchJson`: String) {
        val b = JSONObject(batchJson)
        val links = b.getJSONArray("links").objects().map { it.getString("url") to it.optString("text") }
        present(Request.Links(links, headers(b), b.text("browser")))
    }

    override fun captured(`id`: String, `fileName`: String, `browser`: String, `refreshed`: Boolean) {
        Transfers.ensure(app)
    }
}
