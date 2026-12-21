// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// DESIGN.md: copper accent, deep-sea teal secondary, warm neutrals. Private tabs: teal on deep sea.
private val Light = lightColorScheme(
    primary = Color(0xFFB24E22), onPrimary = Color.White,
    primaryContainer = Color(0xFFF7E4D8), onPrimaryContainer = Color(0xFF5A2410),
    inversePrimary = Color(0xFFE8915F),
    secondary = Color(0xFF1A7F86), onSecondary = Color.White,
    secondaryContainer = Color(0xFFD9EFEF), onSecondaryContainer = Color(0xFF0D4F57),
    tertiary = Color(0xFF0D4F57), onTertiary = Color.White,
    tertiaryContainer = Color(0xFFD9EFEF), onTertiaryContainer = Color(0xFF0D4F57),
    background = Color(0xFFF6F3EF), onBackground = Color(0xFF1E1A17),
    surface = Color.White, onSurface = Color(0xFF1E1A17),
    surfaceVariant = Color(0xFFF5F2EE), onSurfaceVariant = Color(0xFF5F5750),
    surfaceTint = Color(0xFFB24E22),
    inverseSurface = Color(0xFF2E2A27), inverseOnSurface = Color(0xFFF5F2EE),
    error = Color(0xFFB3261E), onError = Color.White,
    outline = Color(0xFF8A817A), outlineVariant = Color(0xFFDDD6CE),
    surfaceBright = Color.White, surfaceDim = Color(0xFFE9E4DE),
    surfaceContainerLowest = Color.White, surfaceContainerLow = Color(0xFFFBF9F6),
    surfaceContainer = Color(0xFFF5F2EE), surfaceContainerHigh = Color(0xFFEFEBE6),
    surfaceContainerHighest = Color(0xFFE9E4DE),
)

private val Dark = darkColorScheme(
    primary = Color(0xFFE8915F), onPrimary = Color(0xFF3A1A0A),
    primaryContainer = Color(0xFF3A2A21), onPrimaryContainer = Color(0xFFF7E4D8),
    inversePrimary = Color(0xFFB24E22),
    secondary = Color(0xFF5CC1C1), onSecondary = Color(0xFF00363A),
    secondaryContainer = Color(0xFF1D3C40), onSecondaryContainer = Color(0xFFCDEDED),
    tertiary = Color(0xFF5CC1C1), onTertiary = Color(0xFF00363A),
    tertiaryContainer = Color(0xFF1D3C40), onTertiaryContainer = Color(0xFFCDEDED),
    background = Color(0xFF1B1E21), onBackground = Color(0xFFECE7E1),
    surface = Color(0xFF1F2326), onSurface = Color(0xFFECE7E1),
    surfaceVariant = Color(0xFF272C30), onSurfaceVariant = Color(0xFFA39C95),
    surfaceTint = Color(0xFFE8915F),
    inverseSurface = Color(0xFFECE7E1), inverseOnSurface = Color(0xFF1F2326),
    error = Color(0xFFF2B8B5), onError = Color(0xFF601410),
    outline = Color(0xFF7A736D), outlineVariant = Color(0xFF363D42),
    surfaceBright = Color(0xFF30363B), surfaceDim = Color(0xFF16191B),
    surfaceContainerLowest = Color(0xFF16191B), surfaceContainerLow = Color(0xFF1B1E21),
    surfaceContainer = Color(0xFF1F2326), surfaceContainerHigh = Color(0xFF272C30),
    surfaceContainerHighest = Color(0xFF30363B),
)

private val Private = Dark.copy(
    primary = Color(0xFF5CC1C1), onPrimary = Color(0xFF00363A),
    primaryContainer = Color(0xFF1D3C40), onPrimaryContainer = Color(0xFFCDEDED),
    background = Color(0xFF0E1E22), surface = Color(0xFF13282D),
    surfaceVariant = Color(0xFF1A3238), onSurfaceVariant = Color(0xFFB4C4C6), surfaceTint = Color(0xFF5CC1C1),
    outlineVariant = Color(0xFF24434A),
    surfaceBright = Color(0xFF213C42), surfaceDim = Color(0xFF0B181B),
    surfaceContainerLowest = Color(0xFF0B181B), surfaceContainerLow = Color(0xFF0E1E22),
    surfaceContainer = Color(0xFF13282D), surfaceContainerHigh = Color(0xFF1A3238),
    surfaceContainerHighest = Color(0xFF213C42),
)

fun ferrixColors(dark: Boolean, private: Boolean): ColorScheme =
    if (private) Private else if (dark) Dark else Light

@Composable
fun FerrixTheme(dark: Boolean, private: Boolean, content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = ferrixColors(dark, private), content = content)
}
