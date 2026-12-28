package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.ListPage
import io.github.ladysharkyshark.curiosa.OpenList
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.Picture
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.CreatorView
import io.github.ladysharkyshark.curiosa.core.ListKind
import io.github.ladysharkyshark.curiosa.kind
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.share
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** How many rows before the end the next page is loaded. */
private const val AHEAD = 8

private enum class HomeTab(val words: String, val kind: ListKind) {
    Recommended(labels.recommended, ListKind.Recommended),
    Popular(labels.popular, ListKind.Popular),
    New(labels.newest, ListKind.Newest),
}

/** The start page, with a list for each tab. */
@Composable
fun HomePage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit) {
    val pager = rememberPagerState { HomeTab.entries.size }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = EDGE, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "Curiosa",
                Modifier.weight(1f).semantics { heading() },
                color = MaterialTheme.colorScheme.primary,
                fontFamily = nameFont,
                fontSize = 32.sp,
            )
            IconAction(R.drawable.settings, labels.settings) { onOpen(Page.Settings) }
        }
        PrimaryTabRow(
            pager.currentPage,
            containerColor = MaterialTheme.colorScheme.background,
            divider = {},
        ) {
            HomeTab.entries.forEachIndexed { place, tab ->
                Tab(
                    selected = place == pager.currentPage,
                    onClick = { scope.launch { pager.animateScrollToPage(place) } },
                    text = { Text(tab.words, style = MaterialTheme.typography.titleMedium) },
                    unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        HorizontalPager(pager, Modifier.weight(1f), key = { HomeTab.entries[it] }) { place ->
            val tab = HomeTab.entries[place]
            VideoGrid(curiosa, curiosa.list(tab, tab.kind), below)
        }
    }
}

/** What someone likes on the sites. */
@Composable
fun FavoritesPage(curiosa: Curiosa, below: PaddingValues, onBack: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.favorites, onBack)
        VideoGrid(curiosa, curiosa.list(Page.Favorites, ListKind.Favorites), below)
    }
}

/** Someone's videos. */
@Composable
fun CreatorPage(curiosa: Curiosa, page: Page.Creator, below: PaddingValues, onBack: () -> Unit) {
    val list = curiosa.list(page, page.kind())
    val open by list.page.collectAsStateWithLifecycle()
    val creator = open?.view?.creator
    val context = LocalContext.current
    Column(Modifier.fillMaxSize()) {
        TopBar(creator?.name?.ifEmpty { null } ?: page.name, onBack) {
            creator?.url?.let { url ->
                IconAction(R.drawable.share, labels.share) { context.share(url) }
            }
        }
        VideoGrid(curiosa, list, below) {
            creator?.let {
                CreatorHead(it, { ai -> list.markCreator(ai) }) { follow ->
                    list.subscribe(follow) { curiosa.subscribed(follow) }
                }
            }
        }
    }
}

@Composable
private fun CreatorHead(creator: CreatorView, onMark: (Boolean) -> Unit, onSubscribe: (Boolean) -> Unit) {
    Column(Modifier.padding(EDGE, 8.dp, EDGE, 12.dp), Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            creator.picture?.let { PictureView(Picture.Person(creator.site, it), Modifier.size(88.dp)) }
            Column(Modifier.weight(1f).align(Alignment.CenterVertically)) {
                Muted(creator.facts)
                if (creator.canSubscribe) {
                    SubscribeButton(creator.subscribed, Modifier.padding(top = 8.dp), onSubscribe)
                }
                // Its words start where the other ones do.
                val words = if (creator.ai) labels.notAi else labels.markAi
                LinkButton(words, Modifier.offset(x = (-12).dp)) { onMark(!creator.ai) }
            }
        }
        creator.description?.let { Text(it, style = MaterialTheme.typography.bodyLarge) }
    }
}

/** A list that goes on as someone scrolls, in as many columns as fit. */
@Composable
fun VideoGrid(
    curiosa: Curiosa,
    list: OpenList,
    below: PaddingValues,
    head: (@Composable () -> Unit)? = null,
) {
    val page by list.page.collectAsStateWithLifecycle()
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    LaunchedEffect(list, changes) { list.follow(changes) }
    // Before that, it would forget where someone was.
    val open = page?.takeIf { it.rows.isNotEmpty() || it.view.loaded || it.view.above.isNotEmpty() }
    if (open == null) {
        Column(Modifier.fillMaxSize()) {
            head?.invoke()
            Box(Modifier.fillMaxWidth().padding(32.dp), Alignment.Center) { Muted(page?.view?.end.orEmpty()) }
        }
        return
    }
    val state = rememberLazyGridState()
    var isAsked by remember(list) { mutableStateOf(false) }
    if (open.view.loaded) isAsked = false
    val reload = {
        isAsked = true
        list.reload()
    }
    // Someone at the top sees what is new there, such as a problem with a site. The list would stay where it
    // was, and hide it.
    val seen = remember(list) { arrayOf<ListPage?>(null) }
    SideEffect {
        val isAtTop = state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0
        if (seen[0] !== open && isAtTop) state.requestScrollToItem(0)
        seen[0] = open
    }
    FollowScroll(list, open, state, if (head == null) 0 else 1)
    PullToRefreshBox(isRefreshing = isAsked, onRefresh = reload, Modifier.fillMaxSize()) {
        LazyVerticalGrid(
            GridCells.Adaptive(340.dp),
            Modifier.fillMaxSize(),
            state,
            contentPadding = below,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val wide: (key: Any, content: @Composable () -> Unit) -> Unit = { key, content ->
                item(key, { GridItemSpan(maxLineSpan) }) { content() }
            }
            head?.let { wide("head", it) }
            open.view.above.forEachIndexed { place, note ->
                wide("above $place") { NoteView(note, Modifier.padding(bottom = 12.dp), list::act) }
            }
            items(open.rows, { "${it.site} ${it.id}" }) { video ->
                VideoCard(video) { curiosa.player.open(video.site, video.id) }
            }
            open.view.below.forEachIndexed { place, note ->
                wide("below $place") { NoteView(note, Modifier.padding(bottom = 12.dp), list::act) }
            }
            wide("end") {
                Box(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(EDGE), Alignment.Center) {
                    Muted(open.view.end)
                }
            }
        }
    }
}

/** Tells the core what is visible, and asks for more close to the end. */
@Composable
private fun FollowScroll(list: OpenList, page: ListPage, state: LazyGridState, heads: Int) {
    val now by rememberUpdatedState(page)
    LaunchedEffect(list, state) {
        snapshotFlow {
                val above = heads + now.view.above.size
                val visible = state.layoutInfo.visibleItemsInfo
                val first = visible.firstOrNull()?.index ?: 0
                val last = visible.lastOrNull()?.index ?: 0
                Triple(maxOf(first - above, 0), last - above, now)
            }
            .distinctUntilChanged()
            .collect { (first, last, page) ->
                if (last in page.rows.indices) list.visible(first, last)
                if (page.view.waits && last >= page.rows.size - AHEAD) list.more()
            }
    }
}
