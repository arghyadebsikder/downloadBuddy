package com.downloadbuddy.android.ui

import android.provider.Settings
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.downloadbuddy.android.R

/** The design's colours, the same as the desktop's. Amber = needs you, red = failed; nothing is green. */
@Immutable
data class Palette(
    val bg: Color,
    /** Panels, row tracks, inputs. */
    val mist: Color,
    val line: Color,
    val ink: Color,
    /** Secondary text and icons. */
    val soft: Color,
    val blue: Color,
    val onBlue: Color,
    /** Progress and what is selected. */
    val fill: Color,
    val amber: Color,
    val amberBg: Color,
    val red: Color,
    val scrim: Color,
)

private val lightPalette = Palette(
    bg = Color(0xFFFFFFFF), mist = Color(0xFFF3F7FF), line = Color(0xFFDBE5F7), ink = Color(0xFF0B1B3A),
    soft = Color(0xFF50628A), blue = Color(0xFF1557FF), onBlue = Color(0xFFFFFFFF), fill = Color(0xFFE1ECFF),
    amber = Color(0xFF9A5B00), amberBg = Color(0xFFFFF3DC), red = Color(0xFFC32330), scrim = Color(0x610B1B3A),
)
private val darkPalette = Palette(
    bg = Color(0xFF0A1326), mist = Color(0xFF111D37), line = Color(0xFF20304F), ink = Color(0xFFEAF0FF),
    soft = Color(0xFF9AACD1), blue = Color(0xFF6E9DFF), onBlue = Color(0xFF07122B), fill = Color(0xFF182C57),
    amber = Color(0xFFFFC766), amberBg = Color(0xFF33270F), red = Color(0xFFFF8A92), scrim = Color(0x80000000),
)

private val LocalPalette = staticCompositionLocalOf { lightPalette }

val palette: Palette
    @Composable @ReadOnlyComposable
    get() = LocalPalette.current

private fun scheme(dark: Boolean, c: Palette) = run {
    val other = if (dark) lightPalette else darkPalette
    // Every slot is set, or Material's default purple shows through in menus, dialogs and chips.
    (if (dark) darkColorScheme() else lightColorScheme()).copy(
        primary = c.blue, onPrimary = c.onBlue, primaryContainer = c.fill, onPrimaryContainer = c.ink,
        secondary = c.blue, onSecondary = c.onBlue, secondaryContainer = c.fill, onSecondaryContainer = c.ink,
        tertiary = c.blue, onTertiary = c.onBlue, tertiaryContainer = c.fill, onTertiaryContainer = c.ink,
        background = c.bg, onBackground = c.ink, surface = c.bg, onSurface = c.ink,
        surfaceVariant = c.mist, onSurfaceVariant = c.soft, surfaceTint = c.bg,
        surfaceBright = c.bg, surfaceDim = c.mist,
        surfaceContainerLowest = c.bg, surfaceContainerLow = c.bg, surfaceContainer = if (dark) c.mist else c.bg,
        surfaceContainerHigh = if (dark) c.mist else c.bg, surfaceContainerHighest = c.mist,
        // Snack bars are the other theme's colours, so their button is the other theme's blue.
        inverseSurface = c.ink, inverseOnSurface = c.bg, inversePrimary = other.blue,
        outline = c.soft, outlineVariant = c.line, error = c.red, onError = c.bg,
        errorContainer = c.amberBg, onErrorContainer = c.red, scrim = c.scrim,
    )
}

private val figtree = FontFamily(
    Font(R.font.figtree_regular, FontWeight.Normal),
    Font(R.font.figtree_medium, FontWeight.Medium),
    Font(R.font.figtree_semibold, FontWeight.SemiBold),
    Font(R.font.figtree_bold, FontWeight.Bold),
)

private fun style(size: Int, weight: FontWeight = FontWeight.Normal, line: Float = 1.4f) = TextStyle(
    fontFamily = figtree,
    fontSize = size.sp,
    fontWeight = weight,
    lineHeight = (size * line).sp,
    fontFeatureSettings = "tnum",
)

private val type = Typography(
    // The total speed at the top of the downloads screen.
    displaySmall = style(34, FontWeight.Bold, 1.1f),
    headlineMedium = style(34, FontWeight.Bold, 1.1f),
    headlineSmall = style(20, FontWeight.Bold, 1.25f),
    // A screen's or window's title.
    titleLarge = style(18, FontWeight.Bold, 1.3f),
    titleMedium = style(15, FontWeight.SemiBold),
    // A section heading.
    titleSmall = style(13, FontWeight.SemiBold),
    bodyLarge = style(14),
    bodyMedium = style(14),
    bodySmall = style(13),
    labelLarge = style(14, FontWeight.SemiBold),
    labelMedium = style(12, FontWeight.Medium),
    labelSmall = style(12, FontWeight.Medium),
)

/** Android's "Remove animations": nothing should keep moving then. */
@Composable
fun reducedMotion(): Boolean {
    val context = LocalContext.current
    return remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

@Composable
fun BuddyTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val colors = if (dark) darkPalette else lightPalette
    CompositionLocalProvider(LocalPalette provides colors) {
        MaterialTheme(
            colorScheme = scheme(dark, colors),
            typography = type,
            shapes = Shapes(
                extraSmall = RoundedCornerShape(10.dp),
                small = RoundedCornerShape(10.dp),
                medium = RoundedCornerShape(12.dp),
                large = RoundedCornerShape(16.dp),
                extraLarge = RoundedCornerShape(28.dp),
            ),
            content = content,
        )
    }
}
