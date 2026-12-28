package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.PlaylistLine
import io.github.ladysharkyshark.curiosa.core.PlaylistPage
import io.github.ladysharkyshark.curiosa.core.PlaylistView
import io.github.ladysharkyshark.curiosa.core.VideoRow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class PlaylistContent(val rows: List<PlaylistLine>, val view: PlaylistView)

/** A playlist on its page. */
class OpenPlaylist(private val curiosa: Curiosa, id: Long, private val scope: CoroutineScope) {
    private val playlist: PlaylistPage by lazy { curiosa.core.playlist(id) }
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _page = MutableStateFlow<PlaylistContent?>(null)
    val page: StateFlow<PlaylistContent?> = _page

    private fun act(action: PlaylistPage.() -> Unit) {
        scope.launch(thread) {
            attempt { playlist.action() }
            val view = playlist.read()
            val before = _page.value?.rows.orEmpty()
            _page.value = PlaylistContent(before.take(view.same.toInt()) + view.rows, view)
        }
    }

    /** For what other pages show too. */
    private fun change(action: PlaylistPage.() -> Unit) = act {
        action()
        curiosa.changed()
    }

    fun refresh() = act { refresh() }

    fun more() = act { more() }

    fun remove(video: VideoRow) = change { remove(video.site, video.id) }

    fun move(video: VideoRow, place: Int) = change { moveTo(video.site, video.id, place.toUInt()) }

    fun rename(name: String) = change { rename(name) }

    fun play(shuffled: Boolean) {
        scope.launch {
            val videos = withContext(thread) { playlist.videos() }
            curiosa.player.playAll(if (shuffled) videos.shuffled() else videos)
        }
    }

    fun downloadAll() = act { downloadAll() }

    /** Its page closes, so this must not stop with it. */
    fun delete() {
        curiosa.scope.launch(thread) {
            attempt { playlist.delete() }
            curiosa.changed()
        }
    }

    fun close() = scope.cancel()
}
