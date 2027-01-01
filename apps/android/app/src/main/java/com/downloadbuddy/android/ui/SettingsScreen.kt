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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TimePicker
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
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

    Scaffold(containerColor = palette.bg, topBar = { ScreenBar(stringResource(R.string.settings), onBack) }) { padding ->
        val c = config ?: return@Scaffold
        Column(
            Modifier.padding(padding).fillMaxSize().verticalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 12.dp, bottom = 32.dp),
        ) {
            error?.let { Note(it, palette.red, Modifier.padding(horizontal = 14.dp)) }

            // ----- Downloads -----
            Group(R.string.group_downloads) {
                var folder by remember { mutableStateOf(app.prefs.folder) }
                val choose = rememberFolderPicker {
                    app.prefs.folder = it
                    folder = it
                }
                Column(Modifier.padding(vertical = 8.dp)) {
                    Text(stringResource(R.string.download_folder))
                    Note(folder?.let { folderName(app, it) } ?: "Downloads/${PublishPaths.FOLDER}")
                    Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        QuietButton(stringResource(R.string.choose_folder), choose)
                        if (folder != null) {
                            TextLink(stringResource(R.string.use_downloads), {
                                app.prefs.folder = null
                                folder = null
                            })
                        }
                    }
                }
                Choice(R.string.connections, c.getInt("maxConnections"), (1..16).map { it to "$it" }) {
                    change("maxConnections", it)
                }
                Choice(R.string.simultaneous, c.getInt("maxActive"), (1..10).map { it to "$it" }) {
                    change("maxActive", it)
                }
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
            }

            // ----- Media -----
            Group(R.string.group_media) {
                val qualities = PLAYLIST_PRESETS.map { it to presetName(it) }
                // Its names are long: the list goes under the label.
                Column(Modifier.padding(vertical = 8.dp)) {
                    Text(stringResource(R.string.default_quality), Modifier.padding(bottom = 6.dp))
                    Picker(c.getString("mediaQuality"), qualities, { change("mediaQuality", it) })
                }
                Toggle(R.string.ytdlp_weekly, c.getBoolean("ytdlpAutoUpdate")) { change("ytdlpAutoUpdate", it) }
                Ytdlp()
            }

            // ----- Torrents -----
            Group(R.string.group_torrents) {
                Number(R.string.ratio_limit, c.getDouble("torrentRatio").let { if (it % 1 == 0.0) "${it.toInt()}" else "$it" }, true) {
                    it.toDoubleOrNull()?.let { v -> change("torrentRatio", v) }
                }
                Number(R.string.seed_minutes, c.getInt("torrentSeedMinutes").toString(), false) {
                    it.toIntOrNull()?.let { v -> change("torrentSeedMinutes", v) }
                }
                Note(stringResource(R.string.torrent_help), modifier = Modifier.padding(vertical = 8.dp))
            }

            // ----- Schedule -----
            Group(R.string.group_schedule) { Schedule() }

            // ----- Background, browser, notifications -----
            Group(R.string.group_background) {
                val power = context.getSystemService(PowerManager::class.java)
                var unrestricted by remember { mutableStateOf(power.isIgnoringBatteryOptimizations(context.packageName)) }
                LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
                    unrestricted = power.isIgnoringBatteryOptimizations(context.packageName)
                }
                Note(
                    stringResource(if (unrestricted) R.string.battery_off else R.string.battery_on),
                    modifier = Modifier.padding(vertical = 8.dp),
                )
                QuietButton(
                    stringResource(R.string.battery_settings),
                    { context.tryStart(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) },
                    Modifier.padding(bottom = 8.dp),
                )
            }

            Group(R.string.group_browser) {
                QuietButton(stringResource(R.string.pairing), onPairing, Modifier.padding(vertical = 8.dp))
            }

            Group(R.string.group_notifications) {
                QuietButton(
                    stringResource(R.string.notification_settings),
                    {
                        context.tryStart(
                            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
                        )
                    },
                    Modifier.padding(vertical = 8.dp),
                )
            }

            Group(R.string.group_about) {
                Column(Modifier.padding(vertical = 8.dp)) {
                    Toggle(R.string.app_update_daily, c.optBoolean("checkUpdates", true)) { change("checkUpdates", it) }
                    UpdateSettings()
                    Note(stringResource(R.string.open_source))
                }
            }
        }
    }
}

private fun applyConditions(app: com.downloadbuddy.android.BuddyApp) {
    app.scope.launch(Dispatchers.IO) {
        app.constraints.apply()
        Transfers.reschedule(app)
    }
}

/** A heading and the card with what belongs under it. */
@Composable
private fun Group(title: Int, content: @Composable () -> Unit) {
    SectionHeading(stringResource(title))
    Panel { content() }
}

@Composable
private fun Toggle(label: Int, on: Boolean, set: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = set).heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(stringResource(label), Modifier.weight(1f).padding(end = 12.dp))
    Switch(on, null)
}

@Composable
private fun <T> Choice(label: Int, value: T, options: List<Pair<T, String>>, pick: (T) -> Unit) = Row(
    Modifier.fillMaxWidth().padding(vertical = 2.dp).heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(stringResource(label), Modifier.weight(1f).padding(end = 12.dp))
    Picker(value, options, pick)
}

/** A number field; `save` gets every edit and ignores what it can't read. */
@Composable
private fun Number(label: Int, value: String, decimal: Boolean, save: (String) -> Unit) {
    var text by remember { mutableStateOf(value) }
    val name = stringResource(label)
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(name, Modifier.weight(1f).padding(end = 12.dp))
        Field(
            text,
            {
                text = it
                save(it.replace(',', '.'))
            },
            "",
            Modifier.width(96.dp).semantics { contentDescription = name },
            keyboard = KeyboardOptions(keyboardType = if (decimal) KeyboardType.Decimal else KeyboardType.Number),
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
    Column(Modifier.padding(vertical = 8.dp)) {
        QuietButton(
            stringResource(R.string.update_ytdlp),
            {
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
            enabled = !updating && app.gateway != null,
        )
        Note(listOfNotNull(version, status).joinToString(", "))
    }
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

    Note(stringResource(R.string.schedule_help), modifier = Modifier.padding(vertical = 8.dp))
    val on = stringResource(R.string.rule_on)
    rules.forEachIndexed { i, r ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Switch(r.enabled, { change(i, r.copy(enabled = it)) }, Modifier.semantics { contentDescription = on })
            FlowRow(
                Modifier.weight(1f).padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                QuietButton(stringResource(R.string.start_at, r.start), { picking = i to true })
                QuietButton(
                    r.stop?.let { stringResource(R.string.stop_at, it) } ?: stringResource(R.string.no_stop),
                    { picking = i to false },
                )
            }
            IconBtn(R.drawable.ic_trash, stringResource(R.string.remove_rule), { save(rules.filterIndexed { n, _ -> n != i }) })
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            days.forEachIndexed { day, name ->
                FilterChip(
                    selected = day in r.days,
                    onClick = { change(i, r.copy(days = if (day in r.days) r.days - day else r.days + day)) },
                    label = { Text(name) },
                    shape = CircleShape,
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = palette.fill,
                        selectedLabelColor = palette.blue,
                    ),
                    border = FilterChipDefaults.filterChipBorder(
                        enabled = true,
                        selected = day in r.days,
                        borderColor = palette.line,
                    ),
                )
            }
        }
    }
    QuietButton(stringResource(R.string.add_rule), { save(rules + Rule()) }, Modifier.padding(vertical = 8.dp))

    picking?.let { (i, start) ->
        val rule = rules[i]
        val now = (if (start) rule.start else rule.stop ?: "07:00").split(':')
        val state = rememberTimePickerState(now[0].toInt(), now[1].toInt(), DateFormat.is24HourFormat(context))
        AlertDialog(
            onDismissRequest = { picking = null },
            text = { TimePicker(state) },
            confirmButton = {
                TextLink(stringResource(R.string.ok), {
                    val time = String.format(Locale.US, "%02d:%02d", state.hour, state.minute)
                    change(i, if (start) rule.copy(start = time) else rule.copy(stop = time))
                    picking = null
                })
            },
            dismissButton = {
                Row {
                    if (!start) {
                        TextLink(stringResource(R.string.no_stop), {
                            change(i, rule.copy(stop = null))
                            picking = null
                        })
                    }
                    TextLink(stringResource(R.string.cancel), { picking = null })
                }
            },
        )
    }
}
