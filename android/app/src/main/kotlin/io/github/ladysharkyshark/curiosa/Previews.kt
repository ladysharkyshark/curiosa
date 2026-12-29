package io.github.ladysharkyshark.curiosa

import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.Play
import io.github.ladysharkyshark.curiosa.core.Preview
import io.github.ladysharkyshark.curiosa.core.Problem
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.core.logLine
import java.io.IOException
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A bit of a video that plays on its card, or an animated picture. */
class PlayingPreview(val video: VideoRow) {
    var player: ExoPlayer? = null
        internal set

    var picture: AnimatedImageDrawable? = null
        internal set
}

/** Plays a bit of a video in a list, without sound. Only one at a time. */
class Previews(private val app: CuriosaApp, private val curiosa: Curiosa) {
    private val _now = MutableStateFlow<PlayingPreview?>(null)
    val now: StateFlow<PlayingPreview?> = _now
    private var work: Job? = null

    /** Plays that of another video, or stops this one. */
    fun toggle(video: VideoRow) {
        val same = _now.value?.video?.let { it.site == video.site && it.id == video.id } == true
        stop()
        if (same) return
        work =
            app.scope.launch {
                try {
                    val preview = curiosa.core.preview(video.site, video.id) ?: return@launch
                    val now = PlayingPreview(video)
                    when (preview) {
                        is Preview.Video -> now.player = play(preview, video.site)
                        is Preview.Picture -> now.picture = decode(preview.bytes)
                    }
                    _now.value = now
                } catch (problem: Problem) {
                    logLine(Level.INFO, "${video.site}: preview failed: $problem")
                } catch (error: IOException) {
                    logLine(Level.INFO, "${video.site}: preview failed: ${error.javaClass.simpleName}")
                }
            }
    }

    /** For a card that isn't visible any more. */
    fun stop(video: VideoRow) {
        if (_now.value?.video == video) stop()
    }

    fun stop() {
        work?.cancel()
        val now = _now.value ?: return
        _now.value = null
        now.player?.release()
        now.picture?.stop()
    }

    private fun play(preview: Preview.Video, site: String): ExoPlayer {
        val requests = Requests()
        requests.use(Play(null, preview.url, false, preview.headers, preview.login, 0u, 0u, emptyList()))
        val player = buildPlayer(app, requests, withSound = false)
        player.repeatMode = Player.REPEAT_MODE_ALL
        player.addListener(
            object : Player.Listener {
                override fun onPlayerError(error: androidx.media3.common.PlaybackException) =
                    logLine(Level.INFO, "$site: preview failed: ${error.errorCodeName}")

                override fun onRenderedFirstFrame() = logLine(Level.INFO, "$site: a preview plays")
            }
        )
        player.setMediaItem(MediaItem.fromUri(preview.url))
        player.prepare()
        player.play()
        return player
    }

    private suspend fun decode(bytes: ByteArray): AnimatedImageDrawable? {
        val source = ImageDecoder.createSource(ByteBuffer.wrap(bytes))
        val picture = withContext(Dispatchers.Default) { ImageDecoder.decodeDrawable(source) }
        if (picture !is AnimatedImageDrawable) return null
        picture.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
        picture.start()
        return picture
    }
}
