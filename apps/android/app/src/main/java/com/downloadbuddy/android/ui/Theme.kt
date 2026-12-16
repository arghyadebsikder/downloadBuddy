package com.downloadbuddy.android.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** State colours, the same as the desktop's tokens.css. */
data class Status(
    val active: Color,
    val done: Color,
    val wait: Color,
    val waitBar: Color,
    val error: Color,
    val process: Color,
    val idle: Color,
)

val LocalStatus = staticCompositionLocalOf { lightStatus }

private val lightStatus = Status(
    Color(0xFF2563EB), Color(0xFF16A34A), Color(0xFFB45309), Color(0xFFD97706),
    Color(0xFFDC2626), Color(0xFF7C3AED), Color(0xFF64748B),
)
private val darkStatus = Status(
    Color(0xFF60A5FA), Color(0xFF4ADE80), Color(0xFFFBBF24), Color(0xFFFBBF24),
    Color(0xFFF87171), Color(0xFFA78BFA), Color(0xFF94A3B8),
)

private fun scheme(dark: Boolean) = run {
    val accent = Color(if (dark) 0xFF60A5FA else 0xFF2563EB)
    val onAccent = Color(if (dark) 0xFF0B1020 else 0xFFFFFFFF)
    val bg = Color(if (dark) 0xFF0B1020 else 0xFFFFFFFF)
    val surface = Color(if (dark) 0xFF131A2E else 0xFFF8FAFC)
    val high = Color(if (dark) 0xFF1B2340 else 0xFFF1F5F9)
    val text = Color(if (dark) 0xFFE2E8F0 else 0xFF0F172A)
    val muted = Color(if (dark) 0xFF94A3B8 else 0xFF64748B)
    val border = Color(if (dark) 0xFF24304A else 0xFFE2E8F0)
    val tint = Color(if (dark) 0xFF1E3A8A else 0xFFDBEAFE)
    val onTint = Color(if (dark) 0xFFDBEAFE else 0xFF1E3A8A)
    val error = if (dark) darkStatus.error else lightStatus.error
    // Every container is set, or Material's default purple shows through in sheets and chips.
    (if (dark) darkColorScheme() else lightColorScheme()).copy(
        primary = accent, onPrimary = onAccent, primaryContainer = tint, onPrimaryContainer = onTint,
        secondary = accent, onSecondary = onAccent, secondaryContainer = tint, onSecondaryContainer = onTint,
        tertiary = accent, onTertiary = onAccent, tertiaryContainer = tint, onTertiaryContainer = onTint,
        background = bg, onBackground = text, surface = surface, onSurface = text,
        surfaceVariant = high, onSurfaceVariant = muted, surfaceTint = accent,
        surfaceContainerLowest = bg, surfaceContainerLow = surface, surfaceContainer = surface,
        surfaceContainerHigh = high, surfaceContainerHighest = high,
        inverseSurface = text, inverseOnSurface = bg, inversePrimary = tint,
        outline = muted, outlineVariant = border, error = error, onError = bg,
    )
}

private fun style(size: Float, weight: FontWeight = FontWeight.Normal) =
    TextStyle(fontSize = size.sp, fontWeight = weight, lineHeight = (size * 1.4f).sp, fontFeatureSettings = "tnum")

private val type = Typography(
    headlineSmall = style(18f, FontWeight.SemiBold),
    titleLarge = style(18f, FontWeight.SemiBold),
    titleMedium = style(15f, FontWeight.SemiBold),
    titleSmall = style(14f, FontWeight.SemiBold),
    bodyLarge = style(15f),
    bodyMedium = style(15f),
    bodySmall = style(13f),
    labelLarge = style(14f, FontWeight.Medium),
    labelMedium = style(12f, FontWeight.Medium),
    labelSmall = style(11.5f, FontWeight.Medium),
)

@Composable
fun BuddyTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    CompositionLocalProvider(LocalStatus provides if (dark) darkStatus else lightStatus) {
        MaterialTheme(
            colorScheme = scheme(dark),
            typography = type,
            shapes = Shapes(
                extraSmall = RoundedCornerShape(6.dp),
                small = RoundedCornerShape(6.dp),
                medium = RoundedCornerShape(10.dp),
                large = RoundedCornerShape(10.dp),
                extraLarge = RoundedCornerShape(10.dp),
            ),
            content = content,
        )
    }
}
