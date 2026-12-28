@file:OptIn(UnstableApi::class)

package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.os.SystemClock
import android.util.Base64
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

class TestVideo(val name: String, val address: String)

private fun file(name: String) = "asset:///videos/$name/index.m3u8"

/** Made by videos.sh. The last one is as `adaptive.rs` in the core joins the playlists of PornHub. */
val testVideos =
    listOf(
        TestVideo("AV1, 1080p", file("av1-1080")),
        TestVideo("AV1, 2160p", file("av1-2160")),
        TestVideo("H.264, 1080p", file("h264-1080")),
        TestVideo("H.264, joined from 480p and 1080p", joined()),
    )

private fun joined(): String {
    val playlist =
        """
        #EXTM3U
        #EXT-X-STREAM-INF:BANDWIDTH=1500000,RESOLUTION=854x480
        ${file("h264-480")}
        #EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080
        ${file("h264-1080")}
        """
            .trimIndent()
    val encoded = Base64.encodeToString(playlist.toByteArray(), Base64.NO_WRAP)
    return "data:application/vnd.apple.mpegurl;base64,$encoded"
}

/** Without those of the emulator, which fail at H.264 when it has no GPU. Phones don't have them. */
private val decoders = MediaCodecSelector { type, secure, tunneling ->
    MediaCodecSelector.DEFAULT.getDecoderInfos(type, secure, tunneling).filterNot {
        it.name.startsWith("c2.goldfish")
    }
}

/** Plays it once without sound. [show] gets the player, and null afterwards. */
suspend fun playVideo(context: Context, video: TestVideo, show: (Player?) -> Unit): String =
    withContext(Dispatchers.Main) {
        val renderers = DefaultRenderersFactory(context).setMediaCodecSelector(decoders)
        val player = ExoPlayer.Builder(context, renderers).build()
        val end = CompletableDeferred<String?>()
        val start = SystemClock.elapsedRealtime()
        var firstPicture: Long? = null
        var decoder: String? = null
        var dropped = 0
        var size = VideoSize.UNKNOWN
        player.addAnalyticsListener(
            object : AnalyticsListener {
                override fun onVideoDecoderInitialized(
                    eventTime: AnalyticsListener.EventTime,
                    decoderName: String,
                    initializedTimestampMs: Long,
                    initializationDurationMs: Long,
                ) {
                    decoder = decoderName
                }

                override fun onDroppedVideoFrames(
                    eventTime: AnalyticsListener.EventTime,
                    droppedFrames: Int,
                    elapsedMs: Long,
                ) {
                    dropped += droppedFrames
                }

                override fun onRenderedFirstFrame(
                    eventTime: AnalyticsListener.EventTime,
                    output: Any,
                    renderTimeMs: Long,
                ) {
                    if (firstPicture == null) firstPicture = SystemClock.elapsedRealtime() - start
                }

                override fun onVideoSizeChanged(
                    eventTime: AnalyticsListener.EventTime,
                    videoSize: VideoSize,
                ) {
                    size = videoSize
                }

                override fun onPlayerError(
                    eventTime: AnalyticsListener.EventTime,
                    error: PlaybackException,
                ) {
                    end.complete("${error.errorCodeName}: ${error.cause}")
                }

                override fun onPlaybackStateChanged(eventTime: AnalyticsListener.EventTime, state: Int) {
                    if (state == Player.STATE_ENDED) end.complete(null)
                }
            }
        )
        try {
            show(player)
            player.volume = 0f
            player.setMediaItem(
                MediaItem.Builder().setUri(video.address).setMimeType(MimeTypes.APPLICATION_M3U8).build()
            )
            player.prepare()
            player.play()
            // They are 8 seconds long.
            var ended = false
            val error = withTimeoutOrNull(40.seconds) { end.await().also { ended = true } }
            val found =
                "${size.width}x${size.height} with $decoder, first picture after $firstPicture ms, " +
                    "$dropped pictures dropped"
            when {
                !ended -> "PROBLEM: it did not end, $found"
                error != null -> "PROBLEM: $error, $found"
                firstPicture == null -> "PROBLEM: no picture, $found"
                else -> found
            }
        } finally {
            show(null)
            player.release()
        }
    }

/** The best decoders for what the sites have. */
fun describeDecoders(): List<String> {
    val infos = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder && !it.isAlias }
    val types = listOf("video/av01", "video/avc", "video/hevc", "video/x-vnd.on2.vp9")
    return types.flatMap { type ->
        val decoders = infos.filter { info -> info.supportedTypes.any { it.equals(type, ignoreCase = true) } }
        if (decoders.isEmpty()) listOf("$type: none") else decoders.map { "$type: ${it.describe(type)}" }
    }
}

private fun MediaCodecInfo.describe(type: String): String {
    val video = getCapabilitiesForType(type).videoCapabilities
    val kind = if (isHardwareAccelerated) "hardware" else "software"
    val uhd = video?.areSizeAndRateSupported(3840, 2160, 60.0) == true
    return "$name, $kind${if (uhd) ", 2160p at 60" else ""}"
}
