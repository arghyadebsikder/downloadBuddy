package com.downloadbuddy.android.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.downloadbuddy.android.R
import com.downloadbuddy.android.formatCode
import com.downloadbuddy.android.formatDuration
import com.downloadbuddy.android.objects
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** The code a browser extension on this phone needs, and the browsers that already have access. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PairingScreen(onBack: () -> Unit) {
    val app = rememberApp()
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf<JSONObject?>(null) }
    var left by remember { mutableStateOf(0L) }
    var browsers by remember { mutableStateOf(emptyList<JSONObject>()) }
    var asked by remember { mutableStateOf(0) }
    var confirming by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf<String?>(null) }

    // Links the browser sends while the app is in the background only show as notifications.
    val context = LocalContext.current
    val notifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    var askedNotifications by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!askedNotifications && Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            askedNotifications = true
            app.prefs.askedNotifications = true // the first download needn't ask again
            notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    // A code is no use while nothing is listening for the browser.
    LaunchedEffect(asked) {
        code = app.io {
            if (app.bridgeError != null) app.startBridge(it)
            if (app.bridgeError == null) JSONObject(it.startPairing()) else null
        }
        failed = app.bridgeError
    }
    LaunchedEffect(Unit) {
        while (true) {
            browsers = JSONArray(app.io { it.pairedBrowsers() }).objects()
            delay(2000)
        }
    }
    LaunchedEffect(code) {
        while (true) {
            left = maxOf(0, (code?.getLong("expiresAt") ?: 0) - System.currentTimeMillis() / 1000)
            delay(1000)
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.pairing)) },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
                    }
                },
            )
        },
    ) { padding ->
        Column(
            Modifier.padding(padding).fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val problem = failed
            if (problem != null) Note(problem, MaterialTheme.colorScheme.error)
            else Text(stringResource(R.string.pairing_intro))
            code?.let {
                if (left > 0) {
                    Text(
                        formatCode(it.getString("code")),
                        style = TextStyle(fontSize = 40.sp, fontWeight = FontWeight.SemiBold, fontFeatureSettings = "tnum"),
                    )
                    Note(stringResource(R.string.expires_in, formatDuration(left)))
                } else {
                    Note(stringResource(R.string.code_expired))
                }
            }
            OutlinedButton(onClick = { asked++ }, shape = MaterialTheme.shapes.small) {
                Text(stringResource(if (problem != null) R.string.check_again else R.string.new_code))
            }
            Note(stringResource(R.string.pairing_note))
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Text(stringResource(R.string.paired_browsers), style = MaterialTheme.typography.titleSmall)
            if (browsers.isEmpty()) Note(stringResource(R.string.none))
            for (b in browsers) {
                val seen = b.getLong(if (b.isNull("lastUsed")) "createdAt" else "lastUsed") * 1000
                Text("${b.getString("label")} (${DateUtils.getRelativeTimeSpanString(seen)})")
            }
            if (browsers.isNotEmpty()) {
                TextButton(onClick = { confirming = true }) {
                    Text(stringResource(R.string.remove_all), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }

    if (confirming) {
        Confirm(
            stringResource(R.string.remove_all_confirm),
            stringResource(R.string.remove_all),
            onConfirm = {
                scope.launch {
                    app.io { it.revokePairings() }
                    browsers = emptyList()
                }
            },
            onDismiss = { confirming = false },
        )
    }
}
