package com.downloadbuddy.android.ui

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import com.downloadbuddy.android.BuddyApp
import com.downloadbuddy.android.PublishPaths
import com.downloadbuddy.android.R

@Composable
fun rememberApp(): BuddyApp = LocalContext.current.applicationContext as BuddyApp

/** Starts an intent; false when nothing on the phone can handle it. */
fun Context.tryStart(intent: Intent): Boolean = try {
    startActivity(intent)
    true
} catch (e: ActivityNotFoundException) {
    false
}

/** A checkbox or radio button whose whole line can be tapped. */
@Composable
fun CheckRow(
    checked: Boolean,
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    trailing: String? = null,
    radio: Boolean = false,
) {
    Row(
        modifier.fillMaxWidth().clickable(onClick = onClick).heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (radio) RadioButton(checked, onClick = null) else Checkbox(checked, onCheckedChange = null)
        Spacer(Modifier.width(12.dp))
        Text(text, Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
        if (trailing != null) {
            Text(
                trailing,
                Modifier.padding(start = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
fun Note(text: String, color: Color = MaterialTheme.colorScheme.onSurfaceVariant) =
    Text(text, color = color, style = MaterialTheme.typography.bodySmall)

/** A button that opens a list to pick one from. */
@Composable
fun <T> Picker(value: T, options: List<Pair<T, String>>, onPick: (T) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        OutlinedButton(onClick = { open = true }, shape = MaterialTheme.shapes.small) {
            Text(options.firstOrNull { it.first == value }?.second ?: value.toString(), maxLines = 1)
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            for ((v, label) in options) {
                DropdownMenuItem(text = { Text(label) }, onClick = { open = false; onPick(v) })
            }
        }
    }
}

/** "Download/Films" for a folder picked in the system's chooser. */
fun folderName(context: Context, uri: String): String =
    Uri.parse(uri).lastPathSegment?.substringAfter(':')?.ifEmpty { null } ?: context.getString(R.string.chosen_folder)

/** Opens the system's folder chooser; `onPick` gets a folder we may keep writing to. */
@Composable
fun rememberFolderPicker(onPick: (String) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            context.contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
            )
            onPick(uri.toString())
        }
    }
    return { launcher.launch(null) }
}

/** "Save to" for one download. null = the default from the settings, "" = Downloads. */
@Composable
fun FolderRow(dest: String?, onPick: (String?) -> Unit) {
    val app = rememberApp()
    val default = app.prefs.folder
    var open by remember { mutableStateOf(false) }
    val choose = rememberFolderPicker { onPick(it) }
    val downloads = "Downloads/${PublishPaths.FOLDER}"
    val current = dest ?: default.orEmpty()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(R.string.save_to))
        Box(Modifier.padding(start = 8.dp)) {
            OutlinedButton(onClick = { open = true }, shape = MaterialTheme.shapes.small) {
                Text(
                    (if (current.isEmpty()) downloads else folderName(app, current)) + " ▾",
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            DropdownMenu(open, onDismissRequest = { open = false }) {
                // Android 8 and 9 have no public Downloads we can write to without a chosen folder.
                if (Build.VERSION.SDK_INT >= 29) {
                    DropdownMenuItem(text = { Text(downloads) }, onClick = { open = false; onPick("") })
                }
                if (default != null) {
                    DropdownMenuItem(text = { Text(folderName(app, default)) }, onClick = { open = false; onPick(null) })
                }
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.choose_folder)) },
                    onClick = { open = false; choose() },
                )
            }
        }
    }
}

/** Before the first download, asks for the notification permission and says why. */
@Composable
fun rememberStartGate(): (() -> Unit) -> Unit {
    val app = rememberApp()
    val context = LocalContext.current
    var waiting by remember { mutableStateOf<(() -> Unit)?>(null) }
    val proceed = {
        val action = waiting
        waiting = null
        action?.invoke()
        Unit
    }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { proceed() }
    if (waiting != null && Build.VERSION.SDK_INT >= 33) {
        AlertDialog(
            onDismissRequest = proceed,
            text = { Text(stringResource(R.string.notification_reason)) },
            confirmButton = {
                TextButton(onClick = { launcher.launch(Manifest.permission.POST_NOTIFICATIONS) }) {
                    Text(stringResource(R.string.allow))
                }
            },
            dismissButton = { TextButton(onClick = proceed) { Text(stringResource(R.string.not_now)) } },
        )
    }
    return { action ->
        val ask = Build.VERSION.SDK_INT >= 33 && !app.prefs.askedNotifications &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        if (ask) {
            app.prefs.askedNotifications = true
            waiting = action
        } else {
            action()
        }
    }
}

/** "Are you sure?" before something that can't be undone. */
@Composable
fun Confirm(text: String, action: String, onConfirm: () -> Unit, onDismiss: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    text = { Text(text) },
    confirmButton = {
        TextButton(onClick = { onConfirm(); onDismiss() }) { Text(action, color = MaterialTheme.colorScheme.error) }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
)

@Composable
fun ButtonRow(content: @Composable () -> Unit) = Row(
    Modifier.fillMaxWidth().padding(vertical = 8.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
) { content() }
