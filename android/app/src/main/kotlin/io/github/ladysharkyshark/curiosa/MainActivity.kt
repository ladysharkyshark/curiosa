package io.github.ladysharkyshark.curiosa

import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.Configuration
import android.graphics.Rect
import android.graphics.drawable.Icon
import android.os.Bundle
import android.util.Rational
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.lifecycleScope
import io.github.ladysharkyshark.curiosa.ui.App
import io.github.ladysharkyshark.curiosa.ui.CuriosaTheme
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch

private const val TOGGLE = "io.github.ladysharkyshark.curiosa.TOGGLE"

/** What Android's small window shows. */
private data class Window(val hasVideo: Boolean, val plays: Boolean, val shape: Float, val place: Rect?)

class MainActivity : ComponentActivity() {
    private val isSmallWindow = MutableStateFlow(false)
    /** Where the video is on the screen, so that the small window grows out of it. */
    private val videoPlace = MutableStateFlow<Rect?>(null)

    private val toggle =
        object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                openVideo()?.togglePlay()
            }
        }

    private fun openVideo() = (app.start.value as? Start.Ready)?.curiosa?.player?.open?.value

    private fun lock() = (app.start.value as? Start.Ready)?.curiosa?.lock

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val bars = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        // The list of recent apps never shows what someone was watching.
        setRecentsScreenshotEnabled(false)
        registerReceiver(toggle, IntentFilter(TOGGLE), RECEIVER_NOT_EXPORTED)
        lifecycleScope.launch { prepareSmallWindow() }
        // Otherwise Android only made the activity again.
        if (savedInstanceState == null) app.arrived.value = intent.arrival()
        setContent { CuriosaTheme { App(app.start, isSmallWindow, videoPlace) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.arrival()?.let { app.arrived.value = it }
    }

    override fun onDestroy() {
        unregisterReceiver(toggle)
        super.onDestroy()
    }

    /** Also when the small window is closed, or the screen goes off. So nothing plays unseen. */
    override fun onStop() {
        openVideo()?.pause()
        lock()?.leave()
        super.onStop()
    }

    override fun onStart() {
        super.onStart()
        if (!isInPictureInPictureMode) lock()?.comeBack()
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        isSmallWindow.value = isInPictureInPictureMode
        if (isInPictureInPictureMode) lock()?.leave() else lock()?.comeBack()
    }

    /** Android opens it by itself when someone leaves the app, but only while a video plays. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private suspend fun prepareSmallWindow() {
        val curiosa = app.start.filterIsInstance<Start.Ready>().first().curiosa
        curiosa.player.open
            .flatMapLatest { video ->
                if (video == null) flowOf(Window(hasVideo = false, plays = false, 16f / 9, null))
                else
                    combine(video.playing, videoPlace) { playing, place ->
                        Window(true, playing.wanted && !playing.hasEnded, playing.shape, place)
                    }
            }
            .distinctUntilChanged()
            .collect { window ->
                val params =
                    PictureInPictureParams.Builder()
                        .setAutoEnterEnabled(window.hasVideo && window.plays)
                        // Android allows nothing narrower or wider.
                        .setAspectRatio(
                            Rational((window.shape.coerceIn(0.42f, 2.38f) * 1000).toInt(), 1000)
                        )
                        .setSourceRectHint(window.place)
                        .setActions(listOf(toggleAction(window.plays)))
                        .build()
                setPictureInPictureParams(params)
            }
    }

    private fun toggleAction(plays: Boolean): RemoteAction {
        val intent = Intent(TOGGLE).setPackage(packageName)
        val press = PendingIntent.getBroadcast(this, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        val icon = Icon.createWithResource(this, if (plays) R.drawable.pause else R.drawable.play)
        val words = if (plays) labels.pause else labels.play
        return RemoteAction(icon, words, words, press)
    }
}
