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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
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
    val history = remember { curiosa.history() }
    val page by history.page.collectAsStateWithLifecycle()
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    LaunchedEffect(changes) { history.refresh() }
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
        val state = rememberLazyListState()
        LaunchedEffect(state, open) {
            snapshotFlow { state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
                .collect { if (open.waits && it >= open.rows.size - 5) history.more() }
        }
        LazyColumn(Modifier.fillMaxSize(), state, contentPadding = below) {
            open.hidden?.let { item("hidden") { Notice(it) } }
            if (open.rows.isEmpty() && open.hidden == null) {
                item("empty") {
                    Muted(
                        if (words.isEmpty()) labels.historyEmpty
                        else labels.historyNothingFound,
                        Modifier.padding(EDGE),
                    )
                }
            }
            items(open.rows, { "${it.video.site} ${it.video.id}" }) { row ->
                HistoryLine(
                    row,
                    Modifier.animateItem(),
                    onRemove = { history.remove(row.video) },
                    onOpen = { curiosa.player.open(row.video.site, row.video.id) },
                )
            }
        }
    }
    if (isAsking) {
        Question(labels.deleteHistoryQuestion, labels.deleteHistory, { isAsking = false }, history::deleteAll)
    }
}

@Composable
private fun HistoryLine(
    row: HistoryRow,
    modifier: Modifier,
    onRemove: () -> Unit,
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
                Muted(row.state)
                ProgressLine(row.part, Modifier.padding(top = 4.dp))
            }
            VideoLine(row.video, Modifier.weight(1f), more, onOpen)
            IconAction(R.drawable.close, labels.removeFromHistory, size = 20.dp, onClick = onRemove)
        }
    }
}
