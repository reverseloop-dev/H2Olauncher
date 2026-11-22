package com.dove6.launcher.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

val Accent = Color(0xFF9CC4FF)
val AccentSoft = Color(0x339CC4FF)
val Panel = Color(0xF2141922)
val PanelSoft = Color(0x9910141C)
val TextPrimary = Color(0xFFF4F7FB)
val TextSecondary = Color(0xB3F4F7FB)

private val Dove6Colors = darkColorScheme(
    primary = Accent,
    onPrimary = Color(0xFF0B0F14),
    secondary = Accent,
    background = Color.Transparent,
    onBackground = TextPrimary,
    surface = Panel,
    onSurface = TextPrimary,
    surfaceVariant = PanelSoft,
    onSurfaceVariant = TextSecondary,
    outline = Color(0x33FFFFFF)
)

@Composable
fun Dove6Theme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = Dove6Colors,
        content = content
    )
}
