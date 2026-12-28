package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.Core
import io.github.ladysharkyshark.curiosa.core.History
import io.github.ladysharkyshark.curiosa.core.HistoryRow
import io.github.ladysharkyshark.curiosa.core.Labels
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.ListKind
import io.github.ladysharkyshark.curiosa.core.ListView
import io.github.ladysharkyshark.curiosa.core.Listener
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.core.Problem
import io.github.ladysharkyshark.curiosa.core.Settings
import io.github.ladysharkyshark.curiosa.core.VideoList
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.core.labels
import io.github.ladysharkyshark.curiosa.core.logLine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** The text of the app, from the Fluent files of the core. */
val labels: Labels by lazy { labels() }

/** The core, and what is open. */
class Curiosa(app: CuriosaApp, val core: Core) {
    val scope = app.scope
    val player = VideoPlayer(app, this)

    /** Goes up when the history, the marks or the settings change, so that pages read them again. */
    private val _changes = MutableStateFlow(0)
    val changes: StateFlow<Int> = _changes

    fun changed() = _changes.update { it + 1 }

    /** Whether someone sees the app. */
    val isVisible = MutableStateFlow(false)
    val subscriptions = OpenSubscriptions(this, scope)
    val downloads = OpenDownloads(app, this, scope, isVisible)

    /** By the page that shows them. They stay while another page is on top. */
    private val lists = HashMap<Any, OpenList>()
    private var history: OpenHistory? = null
    private val sites = HashMap<String, OpenSite>()
    private val playlists = HashMap<Long, OpenPlaylist>()

    fun list(page: Any, kind: ListKind): OpenList =
        lists.getOrPut(page) { OpenList(core, kind, CoroutineScope(scope.coroutineContext + Job()), changes.value) }

    fun history(): OpenHistory = history ?: OpenHistory(core.history(), scope).also { history = it }

    fun playlist(id: Long): OpenPlaylist =
        playlists.getOrPut(id) { OpenPlaylist(this, id, CoroutineScope(scope.coroutineContext + Job())) }

    /** The page for logging in is above that of the site, and uses the same. */
    fun site(id: String): OpenSite =
        sites.getOrPut(id) { OpenSite(this, id, CoroutineScope(scope.coroutineContext + Job())) }

    /** For a page that was closed. */
    fun close(page: Any) {
        if (page is Page.Site) sites.remove(page.id)?.close()
        if (page is Page.Playlist) playlists.remove(page.id)?.close()
        lists.remove(page)?.close()
    }

    /** After someone followed a creator, or stopped that. */
    fun subscribed(follows: Boolean) {
        changed()
        // Only what appears after the first check is new.
        if (follows) subscriptions.check()
    }

    fun changeSettings(settings: Settings) {
        scope.launch(Dispatchers.IO) {
            attempt { core.changeSettings(settings) }
            changed()
        }
    }
}

/** If the library can't be written, the page still shows what is in it. */
fun attempt(action: () -> Unit) {
    try {
        action()
    } catch (problem: Problem) {
        logLine(Level.ERROR, "$problem")
    }
}

/** Only keeps in mind that something changed, because it is called while the core waits. */
class Signal : Listener {
    private val channel = Channel<Unit>(Channel.CONFLATED)

    override fun changed() {
        channel.trySend(Unit)
    }

    /** Runs [read] now, and after every change. */
    suspend fun follow(read: suspend () -> Unit) {
        read()
        for (change in channel) read()
    }
}

/** What a page shows of a list. */
class ListPage(val rows: List<VideoRow>, val view: ListView)

/** A list of videos on a page. */
class OpenList(
    core: Core,
    kind: ListKind,
    private val scope: CoroutineScope,
    /** The changes of the app that it has. */
    private var known: Int,
) {
    private val signal = Signal()
    private val list: VideoList = core.list(kind, signal)
    private val _page = MutableStateFlow<ListPage?>(null)
    val page: StateFlow<ListPage?> = _page

    init {
        scope.launch(Dispatchers.Default) {
            signal.follow {
                val view = list.read()
                val before = _page.value?.rows.orEmpty()
                _page.value = ListPage(before.take(view.same.toInt()) + view.rows, view)
            }
        }
    }

    private fun act(action: VideoList.() -> Unit) {
        scope.launch(Dispatchers.IO) { list.action() }
    }

    fun more() = act { more() }

    /** Reads the library again if something changed, perhaps while another page was on top. */
    fun follow(changes: Int) {
        if (changes != known) act { refresh() }
        known = changes
    }

    /** Asks the sites again. */
    fun reload() = act {
        logLine(Level.INFO, "asks for a list again")
        reload()
    }

    fun visible(first: Int, last: Int) = act { visible(first.toUInt(), last.toUInt()) }

    fun markCreator(ai: Boolean) = act { markCreator(ai) }

    fun subscribe(follow: Boolean, onDone: () -> Unit) = act {
        attempt { subscribe(follow) }
        onDone()
    }

    fun act(action: NoteAction) = act {
        logLine(Level.INFO, "a button in a list: ${action.javaClass.simpleName}")
        when (action) {
            is NoteAction.Retry -> retry(action.site)
            NoteAction.ShowAi -> showAi()
        }
    }

    fun close() {
        scope.cancel()
        list.close()
    }
}

class HistoryPage(val rows: List<HistoryRow>, val waits: Boolean, val hidden: String?)

/** What was watched. There is only one of these. */
class OpenHistory(private val history: History, private val scope: CoroutineScope) {
    /** It is only used by one thread at a time, so that no answer overtakes another. */
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _page = MutableStateFlow<HistoryPage?>(null)
    val page: StateFlow<HistoryPage?> = _page

    private fun act(action: History.() -> Unit) {
        scope.launch(thread) {
            attempt { history.action() }
            val view = history.read()
            val before = _page.value?.rows.orEmpty()
            val rows = before.take(view.same.toInt()) + view.rows
            _page.value = HistoryPage(rows, view.waits, view.hidden)
        }
    }

    fun refresh() = act { refresh() }

    fun more() = act { more() }

    fun search(words: String) = act { search(words) }

    fun remove(video: VideoRow) = act { remove(video.site, video.id) }

    fun deleteAll() = act { deleteAll() }
}
