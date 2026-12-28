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

/** Everything that was watched, by day. */
@Composable
fun HistoryPage(curiosa: Curiosa, below: PaddingValues) {
    val history = remember { curiosa.history() }
    val page by history.page.collectAsStateWithLifecycle()
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    LaunchedEffect(changes) { history.refresh() }
    var words by rememberSaveable { mutableStateOf("") }
    var isAsking by rememberSaveable { mutableStateOf(false) }

    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = EDGE, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "History",
                Modifier.weight(1f).semantics { heading() },
                style = MaterialTheme.typography.headlineSmall,
            )
            if (page?.rows?.isNotEmpty() == true) LinkButton("Delete all") { isAsking = true }
        }
        SearchField(
            words,
            "Search your history",
            Modifier.padding(horizontal = 8.dp),
            onChange = {
                words = it
                history.search(it)
            },
        )
        val open = page ?: return@Column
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
                        if (words.isEmpty()) "Videos that you watch appear here."
                        else "Nothing in your history has these words.",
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
        AlertDialog(
            onDismissRequest = { isAsking = false },
            title = { Text("Delete the whole history?") },
            text = { Text("You can't undo that.") },
            confirmButton = {
                LinkButton("Delete history") {
                    isAsking = false
                    history.deleteAll()
                }
            },
            dismissButton = { LinkButton("Cancel") { isAsking = false } },
        )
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
                Muted(if (row.gone) "${row.state}, no longer on the site" else row.state)
                ProgressLine(row.part, Modifier.padding(top = 4.dp))
            }
            VideoLine(row.video, Modifier.weight(1f), more, onOpen)
            IconAction(R.drawable.close, "Remove from history", size = 20.dp, onClick = onRemove)
        }
    }
}
