package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.shape.CornerSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.ladysharkyshark.curiosa.R

// The numbers are those of the Linux app, in crates/curiosa/src/look.rs. There is only this one theme, for
// day and night.
private val ground = Color(0xFF14322B)
private val panel = Color(0xFF1C4138)
private val incognitoGround = Color(0xFF17151D)
private val incognitoPanel = Color(0xFF0B0A10)
private val text = Color(0xFFF6ECE6)
private val muted = Color(0xFFB3C9BF)
private val pink = Color(0xFFFFA3B5)
private val onPink = Color(0xFF2B1219)
private val problem = Color(0xFFFFD27A)

private fun colors(ground: Color, panel: Color) =
    darkColorScheme(
        primary = pink,
        onPrimary = onPink,
        primaryContainer = pink,
        onPrimaryContainer = onPink,
        secondary = muted,
        onSecondary = ground,
        secondaryContainer = panel,
        onSecondaryContainer = text,
        background = ground,
        onBackground = text,
        surface = ground,
        onSurface = text,
        surfaceVariant = panel,
        onSurfaceVariant = muted,
        surfaceTint = panel,
        surfaceContainerLowest = ground,
        surfaceContainerLow = panel,
        surfaceContainer = panel,
        surfaceContainerHigh = panel,
        surfaceContainerHighest = panel,
        error = problem,
        onError = onPink,
        outline = muted,
        outlineVariant = panel,
    )

// Nobody should miss that it is incognito.
private val usualColors = colors(ground, panel)
private val incognitoColors = colors(incognitoGround, incognitoPanel)

private val alegreyaSans =
    FontFamily(
        Font(R.font.alegreya_sans_regular, FontWeight.Normal),
        Font(R.font.alegreya_sans_medium, FontWeight.Medium),
        Font(R.font.alegreya_sans_bold, FontWeight.Bold),
    )

/** Only for the app's name. */
val nameFont = FontFamily(Font(R.font.alegreya_bold_italic, FontWeight.Bold, FontStyle.Italic))

private val typography =
    Typography().run {
        fun TextStyle.ours(weight: FontWeight = FontWeight.Normal) =
            copy(fontFamily = alegreyaSans, fontWeight = weight)
        Typography(
            displayLarge = displayLarge.ours(FontWeight.Bold),
            displayMedium = displayMedium.ours(FontWeight.Bold),
            displaySmall = displaySmall.ours(FontWeight.Bold),
            headlineLarge = headlineLarge.ours(FontWeight.Bold),
            headlineMedium = headlineMedium.ours(FontWeight.Bold),
            headlineSmall = headlineSmall.ours(FontWeight.Bold),
            titleLarge = titleLarge.ours(FontWeight.Bold),
            titleMedium = titleMedium.ours(FontWeight.Bold),
            titleSmall = titleSmall.ours(FontWeight.Bold),
            bodyLarge = bodyLarge.ours(),
            bodyMedium = bodyMedium.ours(),
            bodySmall = bodySmall.ours(),
            labelLarge = labelLarge.ours(FontWeight.Bold),
            labelMedium = labelMedium.ours(FontWeight.Medium),
            labelSmall = labelSmall.ours(FontWeight.Medium),
        )
    }

private val square = RoundedCornerShape(CornerSize(0.dp))

@Composable
fun CuriosaTheme(isIncognito: Boolean = false, content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (isIncognito) incognitoColors else usualColors,
        shapes = Shapes(square, square, square, square, square),
        typography = typography,
        content = content,
    )
}
