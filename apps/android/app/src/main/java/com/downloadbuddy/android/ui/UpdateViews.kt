package com.downloadbuddy.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.downloadbuddy.android.BuildConfig
import com.downloadbuddy.android.R
import com.downloadbuddy.android.UpdateState

/** What to say about an update that is on offer. */
@Composable
private fun headline(s: UpdateState, version: String): String = when {
    s.percent != null -> stringResource(R.string.app_update_downloading, version, s.percent)
    s.error != null -> s.error
    else -> stringResource(R.string.app_update_ready, version)
}

/** The strip under the header of the list that offers a new version. */
@Composable
fun UpdateBanner() {
    val app = rememberApp()
    val s by app.updates.state.collectAsStateWithLifecycle()
    val release = s.release ?: return
    if (s.later == release.version && s.percent == null) return
    Column(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            .clip(RoundedCornerShape(16.dp)).background(palette.fill)
            .padding(start = 16.dp, end = 8.dp, top = 12.dp, bottom = 4.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Text(headline(s, release.version))
        Row(Modifier.align(Alignment.End), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            if (s.percent == null) {
                TextLink(stringResource(R.string.app_update_later), app.updates::later)
                TextLink(stringResource(if (s.ready) R.string.app_update_install else R.string.app_update_now), app.updates::install)
            }
        }
    }
}

/** The version and the button that looks for a newer one, in Settings. */
@Composable
fun UpdateSettings() {
    val app = rememberApp()
    val s by app.updates.state.collectAsStateWithLifecycle()
    val release = s.release
    Text(stringResource(R.string.version, BuildConfig.VERSION_NAME))
    if (release != null) {
        Note(headline(s, release.version))
        QuietButton(
            stringResource(if (s.ready) R.string.app_update_install else R.string.app_update_now),
            app.updates::install,
            Modifier.padding(vertical = 4.dp),
            enabled = s.percent == null,
        )
    } else {
        s.error?.let { Note(it, palette.red) }
        if (s.upToDate) Note(stringResource(R.string.app_update_latest))
        QuietButton(
            stringResource(if (s.checking) R.string.app_update_checking else R.string.app_update_check),
            { app.updates.check() },
            Modifier.padding(vertical = 4.dp),
            enabled = !s.checking,
        )
    }
}
