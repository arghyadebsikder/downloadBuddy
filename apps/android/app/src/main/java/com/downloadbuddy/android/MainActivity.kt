package com.downloadbuddy.android

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import com.downloadbuddy.android.ui.BuddyTheme
import com.downloadbuddy.android.ui.DetailsScreen
import com.downloadbuddy.android.ui.DownloadsScreen
import com.downloadbuddy.android.ui.PairingScreen
import com.downloadbuddy.android.ui.SettingsScreen
import com.downloadbuddy.android.ui.SheetHost
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    /** A download a notification asked to show. */
    private val show = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) show.value = intent.getStringExtra(EXTRA_DETAILS)
        setContent {
            BuddyTheme {
                // "list", "settings", "pairing" or "details:<id>"
                var screen by rememberSaveable { mutableStateOf("list") }
                var sheet by remember { mutableStateOf<Request?>(null) }
                val wanted = show.value
                LaunchedEffect(wanted) {
                    if (wanted != null) {
                        screen = "details:$wanted"
                        show.value = null
                    }
                }
                BackHandler(screen != "list") { screen = if (screen == "pairing") "settings" else "list" }
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    when {
                        screen == "settings" -> SettingsScreen(onBack = { screen = "list" }, onPairing = { screen = "pairing" })
                        screen == "pairing" -> PairingScreen(onBack = { screen = "settings" })
                        screen.startsWith("details:") -> DetailsScreen(
                            screen.removePrefix("details:"),
                            onBack = { screen = "list" },
                            onRefresh = { sheet = Request.Refresh(it) },
                        )
                        else -> DownloadsScreen(
                            onDetails = { screen = "details:$it" },
                            onSettings = { screen = "settings" },
                            onAdd = { found -> sheet = Request.Link(found.orEmpty(), pasted = found != null) },
                            onRefresh = { sheet = Request.Refresh(it) },
                        )
                    }
                }
                sheet?.let { request ->
                    SheetHost(request, onSwitch = { sheet = it }, onClose = { sheet = null })
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        show.value = intent.getStringExtra(EXTRA_DETAILS)
    }

    // Being on screen is when Android lets background work be started.
    override fun onResume() {
        super.onResume()
        val app = application as BuddyApp
        app.updates.checkIfDue()
        app.scope.launch(Dispatchers.Main) {
            app.io { }
            if (app.repo.busy) Transfers.ensure(app)
        }
    }

    companion object {
        const val EXTRA_DETAILS = "details"
    }
}
