@file:OptIn(UnstableApi::class)

package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.media.MediaCodecList
import androidx.annotation.OptIn
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.text.CueGroup
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import io.github.ladysharkyshark.curiosa.core.CommentsView
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.Play
import io.github.ladysharkyshark.curiosa.core.PlaylistChoice
import io.github.ladysharkyshark.curiosa.core.PlayError
import io.github.ladysharkyshark.curiosa.core.State
import io.github.ladysharkyshark.curiosa.core.VideoCodec
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.core.Watch
import io.github.ladysharkyshark.curiosa.core.WatchView
import io.github.ladysharkyshark.curiosa.core.logLine
import io.github.ladysharkyshark.curiosa.core.logStream
import java.io.IOException
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

val SPEEDS = listOf(0.5f, 0.75f, 1f, 1.25f, 1.5f, 2f)

/** How many answers of the video servers the log has for each stream. All refusals are in it. */
private const val NOTED = 6

/** How often the core gets to know where the video is. */
private val TICK = 250.milliseconds

/** The one video that is open, on its page or small. */
class VideoPlayer(private val app: CuriosaApp, private val curiosa: Curiosa) {
    private val _open = MutableStateFlow<OpenVideo?>(null)
    val open: StateFlow<OpenVideo?> = _open

    /** Whether the page of the video covers the others. */
    private val _isLarge = MutableStateFlow(false)
    val isLarge: StateFlow<Boolean> = _isLarge

    /** What plays after the open one. */
    private val queue = ArrayDeque<VideoRow>()
    private val _hasNext = MutableStateFlow(false)
    val hasNext: StateFlow<Boolean> = _hasNext

    fun open(site: String, id: String) {
        setQueue(emptyList())
        show(site, id)
        _isLarge.value = true
    }

    /**
     * The ordinary page of a short, which stays out of the history of other videos. One that plays already goes
     * on there.
     */
    fun openShort(site: String, id: String, playing: HandedOver? = null) {
        close()
        logLine(Level.INFO, "$site: opens the page of a short")
        _open.value =
            OpenVideo(app, curiosa, site, id, handedOver = playing) { curiosa.core.watchShort(site, id, it) }
        _isLarge.value = true
    }

    private fun setQueue(videos: List<VideoRow>) {
        queue.clear()
        queue.addAll(videos)
        _hasNext.value = queue.isNotEmpty()
    }

    /** One after the other. */
    fun playAll(videos: List<VideoRow>) {
        val first = videos.firstOrNull() ?: return
        logLine(Level.INFO, "plays ${videos.size} videos")
        open(first.site, first.id)
        setQueue(videos.drop(1))
    }

    /** Plays the next one in the same place, small or large. */
    fun next() {
        val video = queue.removeFirstOrNull() ?: return
        _hasNext.value = queue.isNotEmpty()
        show(video.site, video.id)
    }

    private fun show(site: String, id: String) {
        curiosa.previews.stop()
        val now = _open.value
        if (now == null || now.site != site || now.id != id) {
            now?.close()
            logLine(Level.INFO, "$site: opens a video")
            _open.value = OpenVideo(app, curiosa, site, id)
        }
    }

    fun setLarge(large: Boolean) {
        val video = _open.value
        // There is nothing to go on with, and the problem could only be read on its page.
        if (!large && video != null && video.hasFailed) return close()
        _isLarge.value = large
    }

    fun close() {
        closing()
    }

    /** Gives back what still runs, such as saving the position. */
    fun closing(): Job? {
        _open.value?.let { logLine(Level.INFO, "${it.site}: closes the video") }
        val rest = _open.value?.close()
        _open.value = null
        setQueue(emptyList())
        _isLarge.value = false
        return rest
    }
}

/** What the player does at the moment. */
data class Playing(
    /** Whether it should play. It can still wait for data. */
    val wanted: Boolean = false,
    val isWaiting: Boolean = false,
    val hasEnded: Boolean = false,
    val hasPicture: Boolean = false,
    /** Width divided by height. */
    val shape: Float = 16f / 9,
    /** Of the picture now, or 0 before there is one. */
    val height: Int = 0,
    val length: Long = 0,
    val speed: Float = 1f,
    /** `null` is the downloaded file. */
    val stream: Int? = null,
    val subtitles: List<SubtitleChoice> = emptyList(),
    /** What the subtitles say now. */
    val words: String = "",
)

/** A player that goes on in another place, with the video and all that it has loaded. */
class HandedOver internal constructor(
    internal val player: ExoPlayer,
    internal val requests: Requests,
    internal val playing: Playing,
    /** What the player leaves out at the start. */
    internal val leftOut: Long,
)

class SubtitleChoice(val name: String, val isOn: Boolean, val group: Tracks.Group)

/** A video, its page and its player. */
class OpenVideo(
    context: Context,
    private val curiosa: Curiosa,
    val site: String,
    val id: String,
    /** The page for shorts, if it plays there again and again. */
    private val shorts: OpenShorts? = null,
    /** What plays already. */
    handedOver: HandedOver? = null,
    open: (Signal) -> Watch = { curiosa.core.watch(site, id, it) },
) {
    private val scope = CoroutineScope(context.app.scope.coroutineContext + Job())
    /** The library writes to the disk. One at a time, so that nothing overtakes. */
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val signal = Signal()
    private val watch: Watch = open(signal)

    private val _page = MutableStateFlow(watch.read())
    val page: StateFlow<WatchView> = _page
    private val _comments = MutableStateFlow(watch.comments())
    val comments: StateFlow<CommentsView> = _comments
    private val _playing = MutableStateFlow(handedOver?.playing ?: Playing())
    val playing: StateFlow<Playing> = _playing
    private val _position = MutableStateFlow(handedOver?.run { player.currentPosition + leftOut } ?: 0)
    val position: StateFlow<Long> = _position
    /** Says for a moment that the video went on from where it was. */
    private val _carried = MutableStateFlow<String?>(null)
    val carried: StateFlow<String?> = _carried

    private val requests = handedOver?.requests ?: Requests()
    val player: ExoPlayer = handedOver?.player ?: buildPlayer(context, requests)
    private val events = Events()
    private var isStarted = false
    /** Where the video itself starts, behind an intro of the site. */
    private var beginning = 0L
    /** What the player leaves out at the start. It counts from there, and everything else from the real start. */
    private var leftOut = handedOver?.leftOut ?: 0
    private val place: Long
        get() = player.currentPosition + leftOut

    /** Whether it still plays what it had when it was handed over. */
    private var isHandedOver = handedOver != null

    /** Whether another one follows. */
    val hasNext: StateFlow<Boolean>
        get() = curiosa.player.hasNext

    fun next() = curiosa.player.next()

    /** Whether there is a problem, and there never was a picture. */
    val hasFailed: Boolean
        get() = _page.value.state is State.Problem && !_playing.value.hasPicture

    init {
        player.addListener(events)
        if (shorts != null) {
            player.repeatMode = Player.REPEAT_MODE_ONE
            setMuted(shorts.isMuted.value)
        } else if (handedOver != null) {
            player.repeatMode = Player.REPEAT_MODE_OFF
            setMuted(false)
        }
        scope.launch {
            signal.follow {
                val (page, comments) = withContext(thread) { watch.read() to watch.comments() }
                _page.value = page
                _comments.value = comments
                // A file that doesn't play can be followed by what the site has.
                if (page.state != State.Ready) {
                    isStarted = false
                    if (page.state != State.Loading) stopHandedOver()
                } else if (!isStarted) {
                    isStarted = true
                    start(withContext(thread) { watch.start() })
                    curiosa.changed()
                }
            }
        }
        scope.launch {
            while (true) {
                tick()
                delay(TICK)
            }
        }
    }

    /** Its page says why it can't be watched. */
    private fun stopHandedOver() {
        if (isHandedOver) player.stop()
        isHandedOver = false
    }

    private suspend fun start(play: Play?) {
        beginning = play?.beginning?.toLong() ?: 0
        val goesOn = isHandedOver
        isHandedOver = false
        if (!goesOn || play == null) return play(play)
        val position = place
        withContext(thread) { watch.seek(position.toULong()) }
        // The site can give out another address for the same video each time, which would only load it again. A
        // file is better than the site.
        val isSame = player.currentMediaItem?.localConfiguration?.uri == play.url.toUri()
        if ((isSame || play.stream != null) && player.playbackState != Player.STATE_IDLE) {
            _playing.update { it.copy(stream = play.stream?.toInt()) }
            // Otherwise that comes with the first picture.
            withContext(thread) { watch.works() }
        } else {
            val plays = player.playWhenReady
            play(play, position)
            player.playWhenReady = plays
        }
    }

    private val length: Long?
        get() = player.duration.takeIf { it != C.TIME_UNSET }?.plus(leftOut)

    private suspend fun tick() {
        // The core doesn't know yet what plays.
        if (isHandedOver) {
            _position.value = place
            return
        }
        if (player.playbackState != Player.STATE_READY && player.playbackState != Player.STATE_ENDED) return
        // The player can only be asked here, and not on the thread of the core.
        val position = place
        val total = length
        val stopped = !player.playWhenReady || player.playbackState == Player.STATE_ENDED
        _position.value = position
        val (isNew, carried) =
            withContext(thread) {
                watch.at(position.toULong(), total?.toULong(), stopped) to watch.carried()
            }
        _carried.value = carried
        if (isNew) curiosa.changed()
    }

    private fun play(play: Play?, position: Long = play?.position?.toLong() ?: 0) {
        if (play == null) {
            player.stop()
            return
        }
        requests.use(play)
        // Only then does the player load the next round of a short ahead, and starts it without a wait.
        leftOut = if (shorts != null) play.beginning.toLong() else 0
        val item =
            MediaItem.Builder()
                .setUri(play.url)
                .setClippingConfiguration(
                    MediaItem.ClippingConfiguration.Builder().setStartPositionMs(leftOut).build()
                )
                .setMimeType(MimeTypes.APPLICATION_M3U8.takeIf { play.playlist })
                .setSubtitleConfigurations(
                    play.subtitles.map {
                        MediaItem.SubtitleConfiguration.Builder(it.url.toUri())
                            .setMimeType(subtitleType(it.url))
                            .setLanguage(it.language)
                            .setLabel(it.name)
                            .build()
                    }
                )
                .build()
        player.setMediaItem(item, (position - leftOut).coerceAtLeast(0))
        player.prepare()
        player.play()
        _playing.update { it.copy(stream = play.stream?.toInt()) }
    }

    fun togglePlay() {
        logLine(Level.INFO, "$site: play or pause at ${place / 1000} s")
        when {
            _page.value.state is State.Problem -> reload()
            player.playbackState == Player.STATE_ENDED -> {
                seek(0)
                player.play()
            }
            player.playWhenReady -> player.pause()
            else -> player.play()
        }
    }

    fun pause() = player.pause()

    fun seek(position: Long) {
        val place = if (position <= 0) beginning else position.coerceIn(leftOut, length ?: Long.MAX_VALUE)
        _position.value = place
        player.seekTo(place - leftOut)
        scope.launch(thread) { watch.seek(place.toULong()) }
    }

    fun skip(milliseconds: Long) = seek(place + milliseconds)

    /** Without sound, it leaves the music of another app alone. */
    fun setMuted(muted: Boolean) {
        player.volume = if (muted) 0f else 1f
        player.setAudioAttributes(player.audioAttributes, !muted)
    }

    fun setSpeed(speed: Float) = player.setPlaybackSpeed(speed)

    fun choose(stream: UInt?) {
        logLine(Level.INFO, "$site: chooses another quality")
        scope.launch { withContext(thread) { watch.choose(stream) }?.let { play(it) } }
    }

    /** Turns subtitles on, or all off. */
    fun setSubtitles(choice: SubtitleChoice?) {
        val change = player.trackSelectionParameters.buildUpon()
        change.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, choice == null)
        change.clearOverridesOfType(C.TRACK_TYPE_TEXT)
        choice?.let { change.setOverrideForType(TrackSelectionOverride(it.group.mediaTrackGroup, 0)) }
        player.trackSelectionParameters = change.build()
    }

    private fun act(action: Watch.() -> Unit) {
        scope.launch(thread) { watch.action() }
    }

    fun reload() {
        logLine(Level.INFO, "$site: tries the video again")
        isStarted = false
        player.stop()
        if (shorts != null) shorts.reload() else act { reload() }
    }

    fun watchAnyway() = act { watchAnyway() }

    fun moreComments() = act { moreComments() }

    fun toggleReplies(comment: String) = act { toggleReplies(comment) }

    fun subscribe(follow: Boolean) = act {
        attempt { subscribe(follow) }
        curiosa.subscribed(follow)
    }

    fun follow(niche: NicheRow, onDone: () -> Unit = {}) = act {
        attempt { followNiche(niche, !niche.followed) }
        curiosa.changed()
        onDone()
    }

    fun like(like: Boolean) = act { like(like) }

    fun download() = act { attempt { download() } }

    /** All playlists, and which of them have the video. */
    suspend fun playlists(): List<PlaylistChoice> = withContext(thread) { watch.playlists() }

    suspend fun put(playlist: Long, put: Boolean) {
        withContext(thread) { attempt { watch.put(playlist, put) } }
        curiosa.changed()
    }

    suspend fun putInNew(name: String) {
        withContext(thread) { attempt { watch.put(curiosa.core.createPlaylist(name), true) } }
        curiosa.changed()
    }

    fun mark(ai: Boolean) = act {
        mark(ai)
        curiosa.changed()
    }

    fun markCreator(ai: Boolean) = act {
        markCreator(ai)
        curiosa.changed()
    }

    fun close(): Job {
        scope.cancel()
        player.release()
        return closeWatch()
    }

    /** Closes this without its player, which goes on. Nothing if there is no picture yet. */
    fun handOver(): HandedOver? {
        if (!_playing.value.hasPicture || player.playerError != null) return null
        scope.cancel()
        player.removeListener(events)
        closeWatch()
        return HandedOver(player, requests, _playing.value, leftOut)
    }

    private fun closeWatch(): Job {
        // After whatever still runs there.
        return CoroutineScope(thread).launch {
            watch.stop()
            watch.close()
            curiosa.changed()
        }
    }

    private inner class Events : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            _playing.update {
                it.copy(
                    wanted = player.playWhenReady && player.playbackState != Player.STATE_IDLE,
                    isWaiting = player.playbackState == Player.STATE_BUFFERING,
                    hasEnded = player.playbackState == Player.STATE_ENDED,
                    length = length ?: it.length,
                    speed = player.playbackParameters.speed,
                )
            }
        }

        override fun onMediaItemTransition(item: MediaItem?, reason: Int) {
            if (reason != Player.MEDIA_ITEM_TRANSITION_REASON_REPEAT) return
            logLine(Level.INFO, "$site: the short starts again")
            act { if (ended()) curiosa.changed() }
        }

        override fun onRenderedFirstFrame() {
            _playing.update { it.copy(hasPicture = true) }
            val size = player.videoSize
            logLine(Level.INFO, "$site: a picture, ${size.width}x${size.height}")
            act { works() }
        }

        override fun onPlaybackStateChanged(state: Int) {
            val words =
                when (state) {
                    Player.STATE_BUFFERING -> "waits for data"
                    Player.STATE_READY -> "has data"
                    Player.STATE_ENDED -> "is at the end"
                    else -> return
                }
            logLine(Level.INFO, "$site: the player $words at ${place / 1000} s")
            if (state != Player.STATE_ENDED) return
            // Not here, because that closes the player. Shorts start again by themselves.
            if (shorts == null) scope.launch { curiosa.player.next() }
        }

        override fun onVideoSizeChanged(size: VideoSize) {
            if (size.width == 0 || size.height == 0) return
            if (_playing.value.hasPicture) {
                logLine(Level.INFO, "$site: now ${size.width}x${size.height}")
            }
            val shape = size.width * size.pixelWidthHeightRatio / size.height
            _playing.update { it.copy(shape = shape, height = size.height) }
        }

        override fun onTracksChanged(tracks: Tracks) {
            val subtitles =
                tracks.groups
                    .filter { it.type == C.TRACK_TYPE_TEXT && it.isSupported }
                    .map { group ->
                        val format = group.getTrackFormat(0)
                        val name = format.label ?: format.language ?: labels.subtitles
                        SubtitleChoice(name, group.isSelected, group)
                    }
            _playing.update { it.copy(subtitles = subtitles) }
        }

        override fun onCues(cues: CueGroup) {
            val words = cues.cues.mapNotNull { it.text }.joinToString("\n")
            _playing.update { it.copy(words = words) }
        }

        override fun onPlayerError(error: PlaybackException) {
            // Without its message, which can have the address.
            val causes = generateSequence(error.cause) { it.cause }.take(5)
            val kinds = causes.joinToString(" from ") { it.javaClass.simpleName }
            logLine(Level.WARNING, "$site: the player says ${error.errorCodeName}, $kinds")
            scope.launch { play(withContext(thread) { watch.failed(kindOf(error)) }) }
        }
    }
}

private fun kindOf(error: PlaybackException): PlayError =
    when (error.errorCode) {
        PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS,
        PlaybackException.ERROR_CODE_IO_FILE_NOT_FOUND,
        PlaybackException.ERROR_CODE_IO_NO_PERMISSION,
        PlaybackException.ERROR_CODE_IO_INVALID_HTTP_CONTENT_TYPE -> PlayError.REFUSED
        in 2000..2999 -> PlayError.CONNECTION
        PlaybackException.ERROR_CODE_PARSING_CONTAINER_UNSUPPORTED,
        PlaybackException.ERROR_CODE_PARSING_MANIFEST_UNSUPPORTED,
        PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
        PlaybackException.ERROR_CODE_DECODER_QUERY_FAILED,
        PlaybackException.ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES,
        PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED -> PlayError.UNSUPPORTED
        in 3000..4999 -> PlayError.DAMAGED
        else -> PlayError.OTHER
    }

private fun subtitleType(url: String): String =
    when (url.substringBefore('?').substringAfterLast('.').lowercase()) {
        "srt" -> MimeTypes.APPLICATION_SUBRIP
        "ass", "ssa" -> MimeTypes.TEXT_SSA
        else -> MimeTypes.TEXT_VTT
    }

/** Sends what the core wants to have in every request for the video that plays. */
internal class Requests : Call.Factory {
    @Volatile private var play: Play? = null
    private val client = OkHttpClient.Builder().addNetworkInterceptor(::note).build()
    /** How many answers still go into the log, because most of a video is many small pieces. */
    private val left = AtomicInteger()
    /** For a login, because that isn't for whoever a redirect leads to. */
    private val withoutRedirects =
        client.newBuilder().followRedirects(false).followSslRedirects(false).build()

    fun use(play: Play) {
        this.play = play
        left.set(NOTED)
    }

    /** Tells the log what a server answered, for every try and redirect. */
    private fun note(chain: Interceptor.Chain): Response {
        val start = System.nanoTime()
        val url = chain.request().url.toString()
        val time = { "%.2f s".format(Locale.ROOT, (System.nanoTime() - start) / 1e9) }
        val answer =
            try {
                chain.proceed(chain.request())
            } catch (error: IOException) {
                logStream(url, "${error.javaClass.simpleName}, ${time()}")
                throw error
            }
        if (!answer.isSuccessful || left.getAndDecrement() > 0) {
            val names = answer.headers.names().joinToString(" ")
            val more = if (answer.isSuccessful) "" else ", server: ${answer.header("Server")}, headers: $names"
            logStream(url, "${answer.code} over ${answer.protocol}, ${time()}$more")
        }
        return answer
    }

    override fun newCall(request: Request): Call {
        val play = play ?: return client.newCall(request)
        val change = request.newBuilder()
        play.headers.forEach { (name, value) -> change.header(name, value) }
        val login = play.login?.takeIf { isSameServer(play.url, request.url) }
        return if (login == null) client.newCall(change.build())
        else withoutRedirects.newCall(change.header("Authorization", login).build())
    }
}

private fun isSameServer(address: String, url: HttpUrl): Boolean {
    val server = address.toHttpUrlOrNull() ?: return false
    return server.scheme == url.scheme && server.host == url.host && server.port == url.port
}

internal fun buildPlayer(context: Context, requests: Requests, withSound: Boolean = true): ExoPlayer {
    val renderers = DefaultRenderersFactory(context).setMediaCodecSelector(decoders)
    val sources = DefaultMediaSourceFactory(
            DefaultDataSource.Factory(context, OkHttpDataSource.Factory(requests))
        )
    val movie =
        AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
    val player =
        ExoPlayer.Builder(context, renderers)
            .setMediaSourceFactory(sources)
            // Pauses for calls and for other apps with sound.
            .setAudioAttributes(movie.build(), withSound)
            // Pauses when headphones are pulled out.
            .setHandleAudioBecomingNoisy(true)
            .build()
    player.trackSelectionParameters =
        player.trackSelectionParameters
            .buildUpon()
            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
            .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, !withSound)
            .build()
    return player
}

/** Without those of the emulator, which fail at H.264 when it has no GPU. Phones don't have them. */
private val decoders = MediaCodecSelector { type, secure, tunneling ->
    MediaCodecSelector.DEFAULT.getDecoderInfos(type, secure, tunneling).filterNot {
        it.name.startsWith("c2.goldfish")
    }
}

/** What this phone has no decoder for in hardware. It would get hot. */
fun slowCodecs(): List<VideoCodec> {
    val fast =
        MediaCodecList(MediaCodecList.REGULAR_CODECS)
            .codecInfos
            .filter { !it.isEncoder && it.isHardwareAccelerated }
            .flatMap { it.supportedTypes.asList() }
            .map(String::lowercase)
    val types =
        mapOf(
            VideoCodec.AV1 to MimeTypes.VIDEO_AV1,
            VideoCodec.H264 to MimeTypes.VIDEO_H264,
            VideoCodec.H265 to MimeTypes.VIDEO_H265,
            VideoCodec.VP9 to MimeTypes.VIDEO_VP9,
        )
    return types.filterValues { it !in fast }.keys.toList()
}
