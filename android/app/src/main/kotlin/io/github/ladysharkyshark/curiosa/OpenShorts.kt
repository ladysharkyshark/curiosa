package io.github.ladysharkyshark.curiosa

import android.content.Context
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.ShortsList
import io.github.ladysharkyshark.curiosa.core.ShortsView
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.core.logLine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** What the page for shorts shows of its list. */
class ShortsPage(val rows: List<VideoRow>, val view: ShortsView)

/** The page for shorts, of which one plays. */
class OpenShorts(
    private val context: Context,
    private val curiosa: Curiosa,
    private val scope: CoroutineScope,
) {
    private val signal = Signal()
    private val list: ShortsList = curiosa.core.shorts(signal)
    private val _page = MutableStateFlow<ShortsPage?>(null)
    val page: StateFlow<ShortsPage?> = _page

    /** The one that is visible, while the page is. */
    private val _video = MutableStateFlow<OpenVideo?>(null)
    val video: StateFlow<OpenVideo?> = _video

    private val _isMuted = MutableStateFlow(curiosa.core.settings().shortsMuted)
    val isMuted: StateFlow<Boolean> = _isMuted

    private var isVisible = false
    private var isClosed = false
    private var current: VideoRow? = null

    init {
        scope.launch(Dispatchers.Default) {
            signal.follow {
                val view = list.read()
                val before = _page.value?.rows.orEmpty()
                _page.value = ShortsPage(before.take(view.same.toInt()) + view.rows, view)
            }
        }
    }

    /** Plays this one instead of the last one. */
    fun show(row: VideoRow?) {
        val now = current
        if (now?.site == row?.site && now?.id == row?.id && (_video.value != null || row == null)) return
        current = row
        play()
    }

    private fun play() {
        // The old one has to stop first.
        _video.value?.close()
        _video.value = null
        val row = current?.takeIf { isVisible } ?: return
        logLine(Level.INFO, "${row.site}: shows a short")
        _video.value =
            OpenVideo(context, curiosa, row.site, row.id, this) { list.show(row.site, row.id, it) }
    }

    /** Someone came back to it, and can have hidden or marked something. */
    fun start() {
        // The page can be there for a moment longer than this.
        if (isVisible || isClosed) return
        isVisible = true
        list.resume()
        play()
    }

    /** Gives the player of the visible one to another page, and stops. Call [start] when someone comes back. */
    fun handOver(): HandedOver? {
        val playing = _video.value?.handOver()
        if (playing != null) _video.value = null
        stop()
        return playing
    }

    /** Another page is above it, or the app isn't visible. */
    fun stop() {
        if (!isVisible) return
        isVisible = false
        list.stop()
        play()
    }

    fun setMuted(muted: Boolean) {
        _isMuted.value = muted
        _video.value?.setMuted(muted)
        curiosa.changeSettings(curiosa.core.settings().copy(shortsMuted = muted))
    }

    /** Asks for the visible one again. */
    fun reload() {
        list.reload()
        play()
    }

    /** Follows a niche of the visible one, or stops that. */
    fun follow(video: OpenVideo, niche: NicheRow) = video.follow(niche) { list.refresh() }

    /** Asks a site again whose list failed. */
    fun retry(site: String) = list.retry(site)

    fun close(): Job? {
        isVisible = false
        isClosed = true
        scope.cancel()
        val rest = _video.value?.close()
        _video.value = null
        list.close()
        return rest
    }
}
