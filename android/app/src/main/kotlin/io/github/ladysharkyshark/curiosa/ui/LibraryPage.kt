package io.github.ladysharkyshark.curiosa.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.attempt
import io.github.ladysharkyshark.curiosa.core.PlaylistRow
import io.github.ladysharkyshark.curiosa.isActive
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.picture
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private class Shelf(val playlists: List<PlaylistRow>, val hasFavorites: Boolean)

/** What someone keeps: history, downloads and playlists. */
@Composable
fun LibraryPage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit) {
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    val shelf by
        produceState<Shelf?>(null, changes) {
            value = withContext(Dispatchers.IO) { Shelf(curiosa.core.playlists(), curiosa.core.hasFavorites()) }
        }
    val downloads by curiosa.downloads.rows.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var isNaming by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        TabTitle(labels.library)
        LazyColumn(Modifier.fillMaxSize(), contentPadding = below) {
            item("history") { Place(R.drawable.history, labels.history) { onOpen(Page.History) } }
            item("downloads") {
                // What the last one that runs is doing.
                val state = downloads.orEmpty().lastOrNull { it.isActive }?.state
                Place(R.drawable.downloads, labels.downloads, state) { onOpen(Page.Downloads) }
            }
            item("playlists") {
                Row(Modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.Bottom) {
                    Box(Modifier.weight(1f)) { Heading(labels.playlists) }
                    LinkButton(labels.newPlaylist, Modifier.offset(y = 6.dp)) { isNaming = true }
                }
            }
            items(shelf?.playlists.orEmpty(), { it.id }) { playlist ->
                PlaylistCard(playlist, Modifier.animateItem()) { onOpen(Page.Playlist(playlist.id)) }
            }
            if (shelf?.hasFavorites == true) {
                item("favorites") {
                    Place(R.drawable.like, labels.favorites, labels.favoritesFrom) { onOpen(Page.Favorites) }
                }
            }
        }
    }
    if (isNaming) {
        NameDialog("", labels.create, { isNaming = false }) { name ->
            scope.launch {
                withContext(Dispatchers.IO) { attempt { curiosa.core.createPlaylist(name) } }
                curiosa.changed()
            }
        }
    }
}

/** A line that leads to another page. */
@Composable
private fun Place(@DrawableRes icon: Int, title: String, words: String? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).heightIn(min = 60.dp).padding(horizontal = EDGE),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), null, Modifier.size(26.dp))
        Column {
            Text(title, style = MaterialTheme.typography.titleMedium)
            words?.let { Muted(it, maxLines = 1) }
        }
    }
}

@Composable
private fun PlaylistCard(playlist: PlaylistRow, modifier: Modifier, onClick: () -> Unit) {
    Row(
        modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = EDGE, vertical = 6.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        val first = playlist.first
        if (first == null) {
            Box(
                Modifier.width(110.dp).aspectRatio(16f / 9).background(MaterialTheme.colorScheme.surfaceContainer),
                Alignment.Center,
            ) {
                Icon(painterResource(R.drawable.playlists), null, Modifier.size(26.dp))
            }
        } else {
            PictureView(first.picture, Modifier.width(110.dp).aspectRatio(16f / 9))
        }
        Column(Modifier.weight(1f)) {
            Text(
                playlist.name,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
            )
            Muted(playlist.facts)
        }
    }
}
