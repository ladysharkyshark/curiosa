package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.Picture
import io.github.ladysharkyshark.curiosa.SubscriptionsPage as Content
import io.github.ladysharkyshark.curiosa.core.Followed
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page
import kotlinx.coroutines.launch

/** New videos of the creators that someone follows, and a list of them all. */
@Composable
fun SubscriptionsPage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit) {
    val content by curiosa.subscriptions.page.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { curiosa.subscriptions.checkNow() }
    val now = content ?: return
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        TabTitle(labels.subscriptions) {
            if (now.view.new > 0u) LinkButton(labels.markAllSeen, onClick = curiosa.subscriptions::markAllSeen)
        }
        if (now.view.creators.isEmpty() && now.view.niches.isEmpty() && !now.view.hasNiches) {
            Muted(labels.noSubscriptions, Modifier.padding(EDGE))
            return@Column
        }
        // Without a site that has niches, there is no need to know the word.
        val tabs = buildList {
            add(labels.videos)
            add(now.view.creatorsTitle)
            if (now.view.hasNiches || now.view.niches.isNotEmpty()) {
                add(if (now.view.niches.isEmpty()) labels.niches else now.view.nichesTitle)
            }
        }
        val pager = rememberPagerState { tabs.size }
        val scope = rememberCoroutineScope()
        PrimaryTabRow(pager.currentPage, containerColor = MaterialTheme.colorScheme.background, divider = {}) {
            tabs.forEachIndexed { place, words ->
                Tab(
                    selected = place == pager.currentPage,
                    onClick = { scope.launch { pager.animateScrollToPage(place) } },
                    text = { Text(words, style = MaterialTheme.typography.titleMedium) },
                    unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        HorizontalPager(pager, Modifier.weight(1f)) { place ->
            when (place) {
                0 -> NewVideos(curiosa, now, below)
                1 -> Creators(now.view.creators, below, onOpen)
                else -> FollowedNiches(curiosa, now.view.niches, below, onOpen)
            }
        }
    }
}

@Composable
private fun NewVideos(curiosa: Curiosa, content: Content, below: PaddingValues) {
    val state = rememberLazyGridState()
    val now by rememberUpdatedState(content)
    LaunchedEffect(state) {
        snapshotFlow { (state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) to now }
            .collect { (last, page) ->
                if (page.view.waits && last >= page.rows.size - 8) curiosa.subscriptions.more()
            }
    }
    val new = content.rows.filter { it.isNew }
    val seen = content.rows.filterNot { it.isNew }
    LazyVerticalGrid(
        GridCells.Adaptive(340.dp),
        Modifier.fillMaxSize(),
        state,
        contentPadding = below,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        content.view.notes.forEachIndexed { place, words ->
            wide("note $place") { Notice(words, Modifier.padding(bottom = 4.dp)) }
        }
        content.view.hidden?.let { wide("hidden") { Notice(it) } }
        wide("new") { Heading(content.view.newTitle) }
        if (content.rows.isEmpty()) {
            wide("empty") { Muted(labels.newVideosAppear, Modifier.padding(horizontal = EDGE)) }
        }
        items(new, { "${it.video.site} ${it.video.id}" }) { row ->
            VideoCard(row.video, curiosa.previews) { curiosa.player.open(row.video.site, row.video.id) }
        }
        if (seen.isNotEmpty()) wide("seen") { Heading(labels.seen) }
        items(seen, { "${it.video.site} ${it.video.id}" }) { row ->
            VideoCard(row.video, curiosa.previews) { curiosa.player.open(row.video.site, row.video.id) }
        }
    }
}

private fun LazyGridScope.wide(key: String, content: @Composable () -> Unit) =
    item(key, { GridItemSpan(maxLineSpan) }) { content() }

@Composable
private fun Creators(creators: List<Followed>, below: PaddingValues, onOpen: (Page) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = below) {
        if (creators.isEmpty()) {
            item("none") { Muted(labels.noSubscriptions, Modifier.padding(EDGE)) }
            return@LazyColumn
        }
        items(creators, { "${it.person.site} ${it.person.id}" }) { creator ->
            Row(
                Modifier.fillMaxWidth()
                    .clickable { onOpen(creator.person.page()) }
                    .padding(horizontal = EDGE, vertical = 8.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                PictureView(creator.picture?.let { Picture.Person(creator.person.site, it) }, Modifier.size(48.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        creator.person.name,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Muted(creator.siteName)
                }
                if (creator.new > 0u) {
                    Text(
                        "${creator.new}",
                        color = MaterialTheme.colorScheme.primary,
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
        }
        item("local") { Muted(labels.subscriptionsOnPhone, Modifier.padding(EDGE)) }
    }
}
