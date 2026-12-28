package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.HistoryRow
import io.github.ladysharkyshark.curiosa.labels

/** Everything that was watched, by day. */
@Composable
fun HistoryPage(curiosa: Curiosa, below: PaddingValues, onBack: () -> Unit) {
    // Shorts have their own part, so that they don't hide the other videos.
    var isShorts by rememberSaveable { mutableStateOf(false) }
    val history = if (isShorts) curiosa.shortsHistory() else curiosa.history()
    val page by history.page.collectAsStateWithLifecycle()
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    LaunchedEffect(history, changes) { history.refresh() }
    var words by rememberSaveable { mutableStateOf("") }
    var isAsking by rememberSaveable { mutableStateOf(false) }
    val settings = remember(changes) { curiosa.core.settings() }
    val pause = { paused: Boolean ->
        curiosa.changeSettings(curiosa.core.settings().copy(historyPaused = paused))
    }

    Column(Modifier.fillMaxSize()) {
        TopBar(labels.history, onBack) {
            if (!settings.historyPaused) LinkButton(labels.pauseHistory) { pause(true) }
            if (page?.rows?.isNotEmpty() == true) LinkButton(labels.deleteAsk) { isAsking = true }
        }
        SecondaryTabRow(
            if (isShorts) 1 else 0,
            Modifier.padding(bottom = 8.dp),
            containerColor = MaterialTheme.colorScheme.background,
        ) {
            for ((shorts, title) in listOf(false to labels.videos, true to labels.shorts)) {
                Tab(
                    selected = isShorts == shorts,
                    onClick = {
                        isShorts = shorts
                        // Both have their own search.
                        history.search("")
                        words = ""
                    },
                    text = { Text(title, style = MaterialTheme.typography.titleMedium) },
                )
            }
        }
        SearchField(
            words,
            labels.searchHistory,
            Modifier.padding(horizontal = 8.dp),
            onChange = {
                words = it
                history.search(it)
            },
        )
        val open = page ?: return@Column
        if (settings.historyPaused) {
            Notice(labels.historyPaused, Modifier.padding(top = 8.dp), labels.continueHistory) { pause(false) }
        }
        val state = remember(history) { LazyListState() }
        LaunchedEffect(state, open) {
            snapshotFlow { state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
                .collect { if (open.waits && it >= open.rows.size - 5) history.more() }
        }
        LazyColumn(Modifier.fillMaxSize(), state, contentPadding = below) {
            open.hidden?.let { item("hidden") { Notice(it) } }
            if (open.rows.isEmpty() && open.hidden == null) {
                item("empty") {
                    Muted(
                        when {
                            words.isNotEmpty() -> labels.historyNothingFound
                            isShorts -> labels.shortsHistoryEmpty
                            else -> labels.historyEmpty
                        },
                        Modifier.padding(EDGE),
                    )
                }
            }
            items(open.rows, { "${it.video.site} ${it.video.id}" }) { row ->
                HistoryLine(
                    row,
                    Modifier.animateItem(),
                    onRemove = { history.remove(row.video) },
                    // All shorts are here because someone saw their end.
                    hasState = !isShorts,
                    onOpen = {
                        val (site, id) = row.video.site to row.video.id
                        if (isShorts) curiosa.player.openShort(site, id) else curiosa.player.open(site, id)
                    },
                )
            }
        }
    }
    if (isAsking) {
        val (question, button) =
            if (isShorts) labels.deleteShortsHistoryQuestion to labels.deleteShortsHistory
            else labels.deleteHistoryQuestion to labels.deleteHistory
        Question(question, button, { isAsking = false }, history::deleteAll)
    }
}

@Composable
private fun HistoryLine(
    row: HistoryRow,
    modifier: Modifier,
    onRemove: () -> Unit,
    hasState: Boolean,
    onOpen: () -> Unit,
) {
    Column(modifier) {
        row.day?.let {
            Text(
                it,
                Modifier.padding(EDGE, 16.dp, EDGE, 6.dp).semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            val more = @Composable {
                if (hasState) {
                    Muted(row.state)
                    ProgressLine(row.part, Modifier.padding(top = 4.dp))
                }
            }
            VideoLine(row.video, Modifier.weight(1f), more, onOpen)
            IconAction(R.drawable.close, labels.removeFromHistory, size = 20.dp, onClick = onRemove)
        }
    }
}
