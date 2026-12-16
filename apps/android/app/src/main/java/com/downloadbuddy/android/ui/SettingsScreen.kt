package com.downloadbuddy.android.ui

import android.content.Intent
import android.os.PowerManager
import android.provider.Settings
import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringArrayResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import com.downloadbuddy.android.BuildConfig
import com.downloadbuddy.android.PLAYLIST_PRESETS
import com.downloadbuddy.android.PublishPaths
import com.downloadbuddy.android.R
import com.downloadbuddy.android.Rule
import com.downloadbuddy.android.ScheduleReceiver
import com.downloadbuddy.android.Transfers
import com.downloadbuddy.android.ffi.FfiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(onBack: () -> Unit, onPairing: () -> Unit) {
    val app = rememberApp()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var config by remember { mutableStateOf<JSONObject?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) { config = JSONObject(app.io { it.settings() }) }

    fun change(key: String, value: Any) {
        scope.launch {
            try {
                config = JSONObject(app.io { it.setSettings(JSONObject().put(key, value).toString()) })
                error = null
            } catch (e: FfiException.Failed) {
                error = e.detail
            }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.settings)) },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
                    }
                },
            )
        },
    ) { padding ->
        val c = config ?: return@Scaffold
        Column(
            Modifier.padding(padding).fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            error?.let { Note(it, MaterialTheme.colorScheme.error) }

            // ----- Downloads -----
            Group(R.string.group_downloads)
            var folder by remember { mutableStateOf(app.prefs.folder) }
            val choose = rememberFolderPicker {
                app.prefs.folder = it
                folder = it
            }
            Text(stringResource(R.string.download_folder))
            Note(folder?.let { folderName(app, it) } ?: "Downloads/${PublishPaths.FOLDER}")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = choose, shape = MaterialTheme.shapes.small) {
                    Text(stringResource(R.string.choose_folder))
                }
                if (folder != null) {
                    TextButton(onClick = {
                        app.prefs.folder = null
                        folder = null
                    }) { Text(stringResource(R.string.use_downloads)) }
                }
            }
            Choice(R.string.connections, c.getInt("maxConnections"), (1..16).map { it to "$it" }) {
                change("maxConnections", it)
            }
            Choice(R.string.simultaneous, c.getInt("maxActive"), (1..10).map { it to "$it" }) { change("maxActive", it) }
            var wifi by remember { mutableStateOf(app.prefs.wifiOnly) }
            Toggle(R.string.wifi_only, wifi) {
                wifi = it
                app.prefs.wifiOnly = it
                applyConditions(app)
            }
            var charging by remember { mutableStateOf(app.prefs.chargingOnly) }
            Toggle(R.string.charging_only, charging) {
                charging = it
                app.prefs.chargingOnly = it
                applyConditions(app)
            }
            val limit = if (c.isNull("speedLimit")) 0L else c.getLong("speedLimit")
            val off = stringResource(R.string.off)
            val limits = listOf(0L to off) + listOf(256L, 512L).map { it * 1024 to "$it KB/s" } +
                listOf(1L, 2L, 5L, 10L, 20L).map { it * 1024 * 1024 to "$it MB/s" }
            Choice(R.string.speed_limit, limit, limits) { bytes ->
                scope.launch {
                    app.io { it.setSpeedLimit(null, bytes.takeIf { b -> b > 0 }?.toULong()) }
                    config = JSONObject(app.io { it.settings() })
                }
            }

            // ----- Media -----
            Group(R.string.group_media)
            val qualities = PLAYLIST_PRESETS.map { it to presetName(it) }
            Choice(R.string.default_quality, c.getString("mediaQuality"), qualities) { change("mediaQuality", it) }
            Toggle(R.string.ytdlp_weekly, c.getBoolean("ytdlpAutoUpdate")) { change("ytdlpAutoUpdate", it) }
            Ytdlp()

            // ----- Torrents -----
            Group(R.string.group_torrents)
            Number(R.string.ratio_limit, c.getDouble("torrentRatio").let { if (it % 1 == 0.0) "${it.toInt()}" else "$it" }, true) {
                it.toDoubleOrNull()?.let { v -> change("torrentRatio", v) }
            }
            Number(R.string.seed_minutes, c.getInt("torrentSeedMinutes").toString(), false) {
                it.toIntOrNull()?.let { v -> change("torrentSeedMinutes", v) }
            }
            Note(stringResource(R.string.torrent_help))

            // ----- Schedule -----
            Group(R.string.group_schedule)
            Schedule()

            // ----- Background, browser, notifications -----
            Group(R.string.group_background)
            val power = context.getSystemService(PowerManager::class.java)
            var unrestricted by remember { mutableStateOf(power.isIgnoringBatteryOptimizations(context.packageName)) }
            LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
                unrestricted = power.isIgnoringBatteryOptimizations(context.packageName)
            }
            Note(stringResource(if (unrestricted) R.string.battery_off else R.string.battery_on))
            OutlinedButton(
                onClick = { context.tryStart(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) },
                shape = MaterialTheme.shapes.small,
            ) { Text(stringResource(R.string.battery_settings)) }

            Group(R.string.group_browser)
            OutlinedButton(onClick = onPairing, shape = MaterialTheme.shapes.small) { Text(stringResource(R.string.pairing)) }

            Group(R.string.group_notifications)
            OutlinedButton(
                onClick = {
                    context.tryStart(
                        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                            .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
                    )
                },
                shape = MaterialTheme.shapes.small,
            ) { Text(stringResource(R.string.notification_settings)) }

            Group(R.string.group_about)
            Text(stringResource(R.string.version, BuildConfig.VERSION_NAME))
            Note(stringResource(R.string.open_source))
            Column(Modifier.padding(bottom = 32.dp)) {}
        }
    }
}

private fun applyConditions(app: com.downloadbuddy.android.BuddyApp) {
    app.scope.launch(Dispatchers.IO) {
        app.constraints.apply()
        Transfers.reschedule(app)
    }
}

@Composable
private fun Group(title: Int) {
    HorizontalDivider(Modifier.padding(vertical = 12.dp), color = MaterialTheme.colorScheme.outlineVariant)
    Text(stringResource(title), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
}

@Composable
private fun Toggle(label: Int, on: Boolean, set: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(stringResource(label), Modifier.weight(1f))
    Switch(on, set)
}

@Composable
private fun <T> Choice(label: Int, value: T, options: List<Pair<T, String>>, pick: (T) -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(stringResource(label), Modifier.weight(1f))
    Picker(value, options, pick)
}

/** A number field; `save` gets every edit and ignores what it can't read. */
@Composable
private fun Number(label: Int, value: String, decimal: Boolean, save: (String) -> Unit) {
    var text by remember { mutableStateOf(value) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(label), Modifier.weight(1f))
        OutlinedTextField(
            text,
            {
                text = it
                save(it.replace(',', '.'))
            },
            Modifier.width(110.dp),
            keyboardOptions = KeyboardOptions(keyboardType = if (decimal) KeyboardType.Decimal else KeyboardType.Number),
            singleLine = true,
        )
    }
}

@Composable
private fun Ytdlp() {
    val app = rememberApp()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var version by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf<String?>(null) }
    var updating by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        app.io { } // yt-dlp is unpacked before the engine starts
        version = app.gateway?.version()
    }
    OutlinedButton(
        enabled = !updating && app.gateway != null,
        shape = MaterialTheme.shapes.small,
        onClick = {
            updating = true
            status = context.getString(R.string.updating)
            scope.launch {
                status = try {
                    val changed = withContext(Dispatchers.IO) { app.gateway!!.update() }
                    app.prefs.ytdlpChecked = System.currentTimeMillis()
                    version = app.gateway?.version()
                    context.getString(if (changed) R.string.updated else R.string.up_to_date)
                } catch (e: Exception) {
                    e.message ?: context.getString(R.string.update_failed)
                }
                updating = false
            }
        },
    ) { Text(stringResource(R.string.update_ytdlp)) }
    Note(listOfNotNull(version, status).joinToString(" · "))
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun Schedule() {
    val app = rememberApp()
    val context = LocalContext.current
    var rules by remember { mutableStateOf(app.prefs.rules) }
    // Which rule's which time is being picked.
    var picking by remember { mutableStateOf<Pair<Int, Boolean>?>(null) }
    val days = stringArrayResource(R.array.days)

    fun save(next: List<Rule>) {
        rules = next
        app.prefs.rules = next
        ScheduleReceiver.arm(context)
    }
    fun change(i: Int, rule: Rule) = save(rules.mapIndexed { n, r -> if (n == i) rule else r })

    Note(stringResource(R.string.schedule_help))
    rules.forEachIndexed { i, r ->
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Switch(r.enabled, { change(i, r.copy(enabled = it)) })
            OutlinedButton(onClick = { picking = i to true }, shape = MaterialTheme.shapes.small) {
                Text(stringResource(R.string.start_at, r.start))
            }
            OutlinedButton(onClick = { picking = i to false }, shape = MaterialTheme.shapes.small) {
                Text(stringResource(R.string.stop_at, r.stop ?: "—"))
            }
            IconButton(onClick = { save(rules.filterIndexed { n, _ -> n != i }) }) {
                Icon(Icons.Default.Delete, stringResource(R.string.remove_rule))
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            days.forEachIndexed { day, name ->
                FilterChip(
                    selected = day in r.days,
                    onClick = { change(i, r.copy(days = if (day in r.days) r.days - day else r.days + day)) },
                    label = { Text(name) },
                )
            }
        }
    }
    OutlinedButton(onClick = { save(rules + Rule()) }, shape = MaterialTheme.shapes.small) {
        Text(stringResource(R.string.add_rule))
    }

    picking?.let { (i, start) ->
        val rule = rules[i]
        val now = (if (start) rule.start else rule.stop ?: "07:00").split(':')
        val state = rememberTimePickerState(now[0].toInt(), now[1].toInt(), DateFormat.is24HourFormat(context))
        AlertDialog(
            onDismissRequest = { picking = null },
            text = { TimePicker(state) },
            confirmButton = {
                TextButton(onClick = {
                    val time = String.format(Locale.US, "%02d:%02d", state.hour, state.minute)
                    change(i, if (start) rule.copy(start = time) else rule.copy(stop = time))
                    picking = null
                }) { Text(stringResource(R.string.ok)) }
            },
            dismissButton = {
                Row {
                    if (!start) {
                        TextButton(onClick = {
                            change(i, rule.copy(stop = null))
                            picking = null
                        }) { Text(stringResource(R.string.no_stop)) }
                    }
                    TextButton(onClick = { picking = null }) { Text(stringResource(R.string.cancel)) }
                }
            },
        )
    }
}
