package io.github.ladysharkyshark.curiosa.ui

import android.content.Context
import android.content.Intent
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.PlayerSurface
import io.github.ladysharkyshark.curiosa.Progress
import io.github.ladysharkyshark.curiosa.curiosa

/** The only page so far: measures the phone, and shares the result. */
@OptIn(UnstableApi::class)
@Composable
fun MeasureScreen() {
    val context = LocalContext.current
    val measurements = context.curiosa.measurements
    val progress by measurements.progress.collectAsStateWithLifecycle()
    val player by measurements.player.collectAsStateWithLifecycle()
    val isRunning = progress.step != null
    KeepScreenOn(isRunning)

    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                "Curiosa",
                color = MaterialTheme.colorScheme.primary,
                fontFamily = nameFont,
                fontSize = 34.sp,
            )
            Text(explain(progress), style = MaterialTheme.typography.bodyLarge)
            player?.let {
                Box(Modifier.fillMaxWidth().background(Color.Black)) {
                    PlayerSurface(it, Modifier.fillMaxWidth().aspectRatio(16f / 9))
                }
            }
            Report(progress.report, Modifier.weight(1f))
            if (isRunning) {
                LinearProgressIndicator(
                    Modifier.fillMaxWidth(),
                    trackColor = MaterialTheme.colorScheme.surfaceContainer,
                    strokeCap = StrokeCap.Butt,
                )
            } else {
                // At the bottom, where a thumb reaches it.
                if (progress.finished) {
                    BigButton("Share the result") { context.share(progress.report) }
                }
                BigButton(
                    when {
                        progress.interrupted -> "Carry on"
                        progress.finished -> "Measure again"
                        else -> "Measure"
                    },
                    isMain = !progress.finished,
                    onClick = measurements::start,
                )
            }
        }
    }
}

private fun explain(progress: Progress) =
    when {
        progress.step != null -> "Now: ${progress.step}. Please keep the app open."
        progress.interrupted -> "The app ended while it was measuring. It can carry on after that step."
        progress.finished -> "Done. The result says nothing about you, only about this phone."
        else ->
            "This tries how plugins, videos and logins work on this phone. It takes about two minutes, " +
                "makes no sound, and doesn't contact any site."
    }

@Composable
private fun Report(report: String, modifier: Modifier) {
    val scroll = rememberScrollState()
    LaunchedEffect(report, scroll.maxValue) { scroll.scrollTo(scroll.maxValue) }
    SelectionContainer(modifier.fillMaxWidth()) {
        Text(report, Modifier.verticalScroll(scroll), style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun BigButton(words: String, isMain: Boolean = true, onClick: () -> Unit) {
    Button(
        onClick,
        Modifier.fillMaxWidth().heightIn(min = 52.dp),
        // Material's buttons are round whatever the theme says.
        shape = MaterialTheme.shapes.small,
        colors =
            if (isMain) ButtonDefaults.buttonColors() else ButtonDefaults.filledTonalButtonColors(),
    ) {
        Text(words, style = MaterialTheme.typography.titleMedium)
    }
}

@Composable
private fun KeepScreenOn(on: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

private fun Context.share(report: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, report)
    startActivity(Intent.createChooser(send, null))
}
