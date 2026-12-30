package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.net.Uri
import coil3.SingletonImageLoader
import io.github.ladysharkyshark.curiosa.core.Core
import io.github.ladysharkyshark.curiosa.core.History
import io.github.ladysharkyshark.curiosa.core.HistoryRow
import io.github.ladysharkyshark.curiosa.core.Labels
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.ListKind
import io.github.ladysharkyshark.curiosa.core.ListView
import io.github.ladysharkyshark.curiosa.core.Listener
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.core.Problem
import io.github.ladysharkyshark.curiosa.core.Settings
import io.github.ladysharkyshark.curiosa.core.VideoList
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.core.exportNotWritten
import io.github.ladysharkyshark.curiosa.core.importNotRead
import io.github.ladysharkyshark.curiosa.core.labels
import io.github.ladysharkyshark.curiosa.core.logLine
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The text of the app, from the Fluent files of the core. */
val labels: Labels by lazy { labels() }

/** The core, and what is open. */
class Curiosa(private val app: CuriosaApp, val core: Core) {
    val scope = app.scope
    val player = VideoPlayer(app, this)

    val previews = Previews(app, this)

    /** Goes up when the history, the marks or the settings change, so that pages read them again. */
    private val _changes = MutableStateFlow(0)
    val changes: StateFlow<Int> = _changes

    fun changed() = _changes.update { it + 1 }

    /** Whether someone sees the app. */
    val isVisible = MutableStateFlow(false)
    val subscriptions = OpenSubscriptions(this, scope)
    val plugins = OpenPlugins(this, scope)
    val downloads = OpenDownloads(app, this, scope, isVisible)

    val lock = Lock(this)

    private val _wantsWelcome = MutableStateFlow(core.wantsWelcome())
    /** Whether the app is new. Nothing asks the sites before someone goes on. */
    val wantsWelcome: StateFlow<Boolean> = _wantsWelcome

    fun welcomed() {
        _wantsWelcome.value = false
        scope.launch(Dispatchers.IO) { attempt { core.welcomed() } }
    }

    private val _isIncognito = MutableStateFlow(core.isIncognito())
    val isIncognito: StateFlow<Boolean> = _isIncognito

    /** Goes up when all pages have to be forgotten. */
    private val _times = MutableStateFlow(0)
    val times: StateFlow<Int> = _times

    /** By the page that shows them. They stay while another page is on top. */
    private val lists = HashMap<Any, OpenList>()
    private var history: OpenHistory? = null
    private var shortsHistory: OpenHistory? = null
    private var shorts: OpenShorts? = null
    private var niches: OpenNiches? = null
    private val sites = HashMap<String, OpenSite>()
    private val playlists = HashMap<Long, OpenPlaylist>()

    fun list(page: Any, kind: ListKind): OpenList =
        lists.getOrPut(page) { OpenList(core, kind, CoroutineScope(scope.coroutineContext + Job()), changes.value) }

    fun history(): OpenHistory = history ?: OpenHistory(core.history(), scope).also { history = it }

    fun shortsHistory(): OpenHistory =
        shortsHistory ?: OpenHistory(core.shortsHistory(), scope).also { shortsHistory = it }

    fun shorts(): OpenShorts =
        shorts ?: OpenShorts(app, this, CoroutineScope(scope.coroutineContext + Job())).also { shorts = it }

    fun niches(): OpenNiches =
        niches ?: OpenNiches(this, CoroutineScope(scope.coroutineContext + Job())).also { niches = it }

    private fun closeNiches() {
        niches?.close()
        niches = null
    }

    private fun closeShorts(): Job? = shorts?.close().also { shorts = null }

    fun playlist(id: Long): OpenPlaylist =
        playlists.getOrPut(id) { OpenPlaylist(this, id, CoroutineScope(scope.coroutineContext + Job())) }

    /** The page for logging in is above that of the site, and uses the same. */
    fun site(id: String): OpenSite =
        sites.getOrPut(id) { OpenSite(this, id, CoroutineScope(scope.coroutineContext + Job())) }

    /** For a page that was closed. */
    fun close(page: Any) {
        if (page is Page.Shorts) closeShorts()
        if (page is Page.Niches) closeNiches()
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

    /** Follows a niche, or stops that. */
    fun follow(niche: NicheRow) {
        scope.launch(Dispatchers.IO) {
            attempt { core.followNiche(niche, !niche.followed) }
            changed()
        }
    }

    /** Leaving it closes everything first, so that nothing of it is remembered. */
    fun setIncognito(on: Boolean) {
        scope.launch {
            if (!on) {
                player.closing()?.join()
                closeShorts()?.join()
                closeNiches()
                previews.stop()
                val open = lists.values.toList()
                lists.clear()
                open.forEach(OpenList::close)
                history = null
                shortsHistory = null
                SingletonImageLoader.get(app).memoryCache?.clear()
            }
            withContext(Dispatchers.IO) { attempt { core.setIncognito(on) } }
            _isIncognito.value = core.isIncognito()
            if (!on) _times.update { it + 1 }
            plugins.refresh()
            changed()
        }
    }

    fun changeSettings(settings: Settings) {
        scope.launch(Dispatchers.IO) {
            attempt { core.changeSettings(settings) }
            plugins.refresh()
            changed()
        }
    }
}

/** Asks for one thing, and tells what came of it. */
private fun Curiosa.tell(onDone: (String, Boolean) -> Unit, action: () -> String) {
    scope.launch {
        val (words, worked) =
            withContext(Dispatchers.IO) {
                try {
                    action() to true
                } catch (problem: Problem) {
                    problem.message.orEmpty() to false
                }
            }
        onDone(words, worked)
        changed()
    }
}

fun Curiosa.exportTo(context: Context, place: Uri, onDone: (String, Boolean) -> Unit) {
    var problem: String? = null
    tell({ words, worked -> onDone(problem ?: words, worked && problem == null) }) {
        val file = core.exportLibrary()
        try {
            val out = context.contentResolver.openOutputStream(place, "wt") ?: throw IOException()
            out.use { it.write(file.toByteArray()) }
        } catch (error: IOException) {
            problem = exportNotWritten(error.message.orEmpty())
        }
        labels.exportDone
    }
}

fun Curiosa.importFrom(context: Context, place: Uri, onDone: (String, Boolean) -> Unit) {
    var problem: String? = null
    val done = { words: String, worked: Boolean ->
        onDone(problem ?: words, worked && problem == null)
        // Only what appears after the first check is new.
        subscriptions.check()
    }
    tell(done) {
        try {
            val file = context.contentResolver.openInputStream(place) ?: throw IOException()
            core.importLibrary(file.use { it.readBytes() }.decodeToString())
        } catch (error: IOException) {
            importNotRead(error.message.orEmpty()).also { problem = it }
        }
    }
}

fun Curiosa.deleteEverything(onDone: (String, Boolean) -> Unit) = tell(onDone) { core.deleteEverything() }

/** If the library can't be written, the page still shows what is in it. */
inline fun attempt(action: () -> Unit) {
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
            // Opens another page.
            is NoteAction.LogIn,
            NoteAction.FindNiches -> {}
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
