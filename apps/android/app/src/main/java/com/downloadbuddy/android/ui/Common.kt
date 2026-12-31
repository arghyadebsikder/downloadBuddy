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
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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

/** A blue outline on whatever a keyboard or remote is on (touch gives nothing focus). */
@Composable
fun Modifier.focusRing(shape: Shape): Modifier {
    var focused by remember { mutableStateOf(false) }
    val color = palette.blue
    return onFocusChanged { focused = it.isFocused }
        .then(if (focused) Modifier.border(2.dp, color, shape) else Modifier)
}

/** A button that is only an icon, 48 dp to the touch. */
@Composable
fun IconBtn(
    icon: Int,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = palette.soft,
) = IconButton(onClick = onClick, modifier = modifier.focusRing(CircleShape).size(48.dp)) {
    Icon(painterResource(icon), label, Modifier.size(20.dp), tint = tint)
}

/** The one filled button of a view. `big`: the main button at the bottom of the screen or a sheet. */
@Composable
fun PrimaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    big: Boolean = false,
    icon: Int? = null,
    busy: Boolean = false,
) {
    val shape = RoundedCornerShape(if (big) 18.dp else 10.dp)
    Button(
        onClick = onClick,
        modifier = modifier.focusRing(shape).heightIn(min = if (big) 56.dp else 44.dp),
        enabled = enabled && !busy,
        shape = shape,
        contentPadding = PaddingValues(horizontal = 18.dp, vertical = 8.dp),
    ) {
        if (busy) {
            CircularProgressIndicator(Modifier.size(18.dp), color = LocalContentColor.current, strokeWidth = 2.dp)
            Spacer(Modifier.width(10.dp))
        } else if (icon != null) {
            Icon(painterResource(icon), null, Modifier.size(22.dp))
            Spacer(Modifier.width(10.dp))
        }
        val style = MaterialTheme.typography.labelLarge
        // Two lines, so that large text doesn't lose what the button says.
        Text(
            text,
            style = if (big) style.copy(fontSize = 17.sp) else style,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Every other button: an outline. */
@Composable
fun QuietButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    color: Color = palette.ink,
    height: Dp = 44.dp,
) {
    val shape = RoundedCornerShape(10.dp)
    OutlinedButton(
        onClick = onClick,
        modifier = modifier.focusRing(shape).heightIn(min = height),
        enabled = enabled,
        shape = shape,
        border = BorderStroke(1.dp, palette.line),
        contentPadding = PaddingValues(horizontal = 18.dp, vertical = 8.dp),
    ) {
        Text(text, color = if (enabled) color else palette.soft, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A button that is only words. */
@Composable
fun TextLink(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, color: Color = palette.blue) {
    val shape = RoundedCornerShape(10.dp)
    TextButton(onClick = onClick, modifier = modifier.focusRing(shape), shape = shape) { Text(text, color = color) }
}

@Composable
fun Note(text: String, color: Color = palette.soft, modifier: Modifier = Modifier) =
    Text(text, modifier, color = color, style = MaterialTheme.typography.bodySmall)

@Composable
fun SectionHeading(text: String, modifier: Modifier = Modifier.padding(start = 14.dp, top = 22.dp, bottom = 8.dp)) =
    Text(text, modifier.semantics { heading() }, color = palette.soft, style = MaterialTheme.typography.titleSmall)

/** A mist card that holds what belongs together. */
@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) = Column(
    modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.mist)
        .padding(horizontal = 16.dp, vertical = 8.dp),
    content = content,
)

/** The bar over a screen that can be gone back from. */
@Composable
fun ScreenBar(title: String, onBack: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(palette.bg).statusBarsPadding().padding(horizontal = 8.dp).heightIn(min = 60.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    IconBtn(R.drawable.ic_back, stringResource(R.string.back), onBack)
    Text(
        title,
        Modifier.padding(start = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.titleLarge,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** A checkbox whose whole line can be tapped. `detail` is a second line under the text. */
@Composable
fun CheckRow(
    checked: Boolean,
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    trailing: String? = null,
    detail: String? = null,
) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier.fillMaxWidth().clip(shape).focusRing(shape)
            .toggleable(checked, role = Role.Checkbox, onValueChange = { onClick() })
            .heightIn(min = 48.dp).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked, onCheckedChange = null)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
            Text(text, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (detail != null) {
                Text(
                    detail,
                    color = palette.soft,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (trailing != null) Note(trailing, modifier = Modifier.padding(start = 8.dp))
    }
}

/** One of several to pick: the picked line is filled. */
@Composable
fun ChoiceRow(selected: Boolean, label: String, onClick: () -> Unit, trailing: @Composable (() -> Unit)? = null) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(if (selected) palette.fill else Color.Transparent)
            .focusRing(shape).selectable(selected, role = Role.RadioButton, onClick = onClick)
            .heightIn(min = 48.dp).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(18.dp).border(if (selected) 6.dp else 1.5.dp, if (selected) palette.blue else palette.soft, CircleShape))
        Spacer(Modifier.width(12.dp))
        Text(
            label,
            Modifier.weight(1f).padding(vertical = 4.dp),
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (trailing != null) {
            Spacer(Modifier.width(8.dp))
            trailing()
        }
    }
}

/** A button that opens a list to pick one from. */
@Composable
fun <T> Picker(value: T, options: List<Pair<T, String>>, onPick: (T) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    Box(modifier) {
        Row(
            Modifier.clip(shape).background(palette.bg).border(1.dp, palette.line, shape).focusRing(shape)
                .clickable(role = Role.DropdownList) { open = true }
                .heightIn(min = 48.dp).padding(start = 14.dp, end = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                options.firstOrNull { it.first == value }?.second ?: value.toString(),
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
            )
            Spacer(Modifier.width(8.dp))
            Icon(painterResource(R.drawable.ic_chevron_down), null, Modifier.size(18.dp), tint = palette.soft)
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            for ((v, label) in options) {
                DropdownMenuItem(
                    text = { Text(label, fontWeight = if (v == value) FontWeight.SemiBold else FontWeight.Normal) },
                    trailingIcon = if (v == value) {
                        { Icon(painterResource(R.drawable.ic_check), null, Modifier.size(18.dp), tint = palette.blue) }
                    } else null,
                    onClick = { open = false; onPick(v) },
                )
            }
        }
    }
}

/** A text box: mist with a line around it, its name inside. */
@Composable
fun Field(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier.fillMaxWidth(),
    singleLine: Boolean = true,
    isError: Boolean = false,
    supporting: String? = null,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    val edge = when {
        isError -> palette.red
        focused -> palette.blue
        else -> palette.line
    }
    Column(modifier) {
        TextField(
            value,
            onValueChange,
            Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }
                .border(if (focused || isError) 2.dp else 1.dp, edge, shape),
            label = if (label.isEmpty()) null else {
                { Text(label) }
            },
            singleLine = singleLine,
            maxLines = if (singleLine) 1 else 3,
            isError = isError,
            keyboardOptions = keyboard,
            shape = shape,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = palette.mist,
                unfocusedContainerColor = palette.mist,
                errorContainerColor = palette.mist,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                errorIndicatorColor = Color.Transparent,
            ),
        )
        if (supporting != null) {
            Note(supporting, if (isError) palette.red else palette.soft, Modifier.padding(start = 14.dp, top = 4.dp))
        }
    }
}

/** A spinner with what is being waited for. */
@Composable
fun Busy(text: String) = Row(
    Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
) {
    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    Text(text, color = palette.soft)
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

/** Where one download is saved, with "Change". null = the default from the settings, "" = Downloads. */
@Composable
fun FolderRow(dest: String?, onPick: (String?) -> Unit) {
    val app = rememberApp()
    val default = app.prefs.folder
    var open by remember { mutableStateOf(false) }
    val choose = rememberFolderPicker { onPick(it) }
    val downloads = "Downloads/${PublishPaths.FOLDER}"
    val current = dest ?: default.orEmpty()
    val shape = RoundedCornerShape(12.dp)
    Box {
        Row(
            Modifier.fillMaxWidth().clip(shape).focusRing(shape)
                .clickable(onClickLabel = stringResource(R.string.change), role = Role.DropdownList) { open = true }
                .heightIn(min = 48.dp).padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_folder), stringResource(R.string.save_to), Modifier.size(20.dp), tint = palette.soft)
            Text(
                if (current.isEmpty()) downloads else folderName(app, current),
                Modifier.weight(1f).padding(horizontal = 10.dp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(stringResource(R.string.change), color = palette.blue, fontWeight = FontWeight.SemiBold)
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
