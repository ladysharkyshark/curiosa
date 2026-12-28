package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.Picture
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.NicheView
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.kind
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page

private const val AHEAD = 8

/** All niches of the sites, or those that fit some words. */
@Composable
fun NichesPage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit, onBack: () -> Unit) {
    val niches = remember { curiosa.niches() }
    val page by niches.page.collectAsStateWithLifecycle()
    val state = rememberLazyListState()
    val now by rememberUpdatedState(page)
    LaunchedEffect(state) {
        snapshotFlow { (state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) to now }
            .collect { (last, page) ->
                if (page?.waits == true && last >= page.rows.size - AHEAD) niches.more()
            }
    }
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.findNiches, onBack)
        SearchField(
            "",
            labels.searchNiches,
            Modifier.fillMaxWidth()
                .padding(start = EDGE, end = EDGE, bottom = 6.dp)
                .background(MaterialTheme.colorScheme.surfaceContainer),
            takesFocus = false,
            onSearch = niches::search,
        )
        LazyColumn(Modifier.fillMaxSize(), state, contentPadding = below) {
            val open = page ?: return@LazyColumn
            items(open.rows, { "${it.site} ${it.id}" }) { niche ->
                NicheLine(niche, { onOpen(niche.page()) }) { curiosa.follow(niche) }
            }
            items(open.notes) { note ->
                NoteView(note) { if (it is NoteAction.Retry) niches.retry(it.site) }
            }
            item("end") {
                Box(Modifier.fillMaxWidth().padding(EDGE), Alignment.Center) { Muted(open.end) }
            }
        }
    }
}

/** The videos of a niche. */
@Composable
fun NichePage(curiosa: Curiosa, page: Page.Niche, below: PaddingValues, onBack: () -> Unit) {
    val list = curiosa.list(page, page.kind())
    val open by list.page.collectAsStateWithLifecycle()
    val niche = open?.view?.niche
    Column(Modifier.fillMaxSize()) {
        TopBar(niche?.row?.name ?: page.name, onBack)
        VideoGrid(curiosa, list, below) { niche?.let { NicheHead(it) { curiosa.follow(it.row) } } }
    }
}

@Composable
private fun NicheHead(niche: NicheView, onFollow: () -> Unit) {
    val row = niche.row
    Column(Modifier.padding(EDGE, 8.dp, EDGE, 12.dp), Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            row.picture?.let { PictureView(Picture.Person(row.site, it), Modifier.size(88.dp)) }
            Column(Modifier.weight(1f).align(Alignment.CenterVertically)) {
                Muted(row.facts)
                FollowButton(row, Modifier.padding(top = 8.dp), onFollow)
            }
        }
        niche.description?.let { Text(it, style = MaterialTheme.typography.bodyLarge) }
    }
}

@Composable
private fun FollowButton(niche: NicheRow, modifier: Modifier = Modifier, onFollow: () -> Unit) {
    if (!niche.canFollow) return
    val words = if (niche.followed) labels.following else labels.follow
    BigButton(words, modifier, isMain = !niche.followed, onClick = onFollow)
}

/** A niche with the button to follow it. */
@Composable
fun NicheLine(niche: NicheRow, onOpen: () -> Unit, onFollow: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(horizontal = EDGE, vertical = 6.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        PictureView(niche.picture?.let { Picture.Person(niche.site, it) }, Modifier.size(56.dp))
        Column(Modifier.weight(1f)) {
            Text(
                niche.name,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
            )
            Muted(niche.facts)
        }
        // With one width for both words, the lines beside it don't break anew.
        FollowButton(niche, Modifier.widthIn(min = 124.dp), onFollow)
    }
}

/** The niches that someone follows, and the way to more. */
@Composable
fun FollowedNiches(curiosa: Curiosa, niches: List<NicheRow>, below: PaddingValues, onOpen: (Page) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = below) {
        if (niches.isEmpty()) item("none") { Muted(labels.noNichesFollowed, Modifier.padding(EDGE)) }
        item("find") {
            LinkButton(labels.findNiches, Modifier.padding(horizontal = 4.dp)) { onOpen(Page.Niches) }
        }
        items(niches, { "${it.site} ${it.id}" }) { niche ->
            NicheLine(niche, { onOpen(niche.page()) }) { curiosa.follow(niche) }
        }
    }
}

/** The names of a short's niches in one line. */
@Composable
fun NicheNames(niches: List<NicheRow>, onClick: () -> Unit) {
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(vertical = 4.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        for (niche in niches) {
            Box(
                Modifier.background(Color.Black.copy(alpha = 0.5f))
                    .clickable(onClickLabel = labels.nichesOfShort, onClick = onClick)
                    .heightIn(min = 40.dp)
                    .padding(horizontal = 12.dp),
                Alignment.Center,
            ) {
                val color = if (niche.followed) MaterialTheme.colorScheme.primary else Color.White
                Text(niche.name, color = color, style = MaterialTheme.typography.titleSmall)
            }
        }
    }
}

/** The niches of a short, to follow them. */
@Composable
fun NicheSheet(niches: List<NicheRow>, onClose: () -> Unit, onOpen: (Page) -> Unit, onFollow: (NicheRow) -> Unit) {
    Sheet(onClose) {
        Text(
            labels.nichesOfShort,
            Modifier.padding(EDGE, 0.dp, EDGE, 8.dp).semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        for (niche in niches) {
            NicheLine(
                niche,
                {
                    onClose()
                    onOpen(niche.page())
                },
            ) {
                onFollow(niche)
            }
        }
    }
}
