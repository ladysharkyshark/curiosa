package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.PlaylistLine
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.labels

private val PlaylistLine.key
    get() = "${video.site} ${video.id}"

/** The order while someone drags a video. */
private class Order(rows: List<PlaylistLine>, private val list: LazyListState, private val heads: () -> Int) {
    var rows by mutableStateOf(rows)
        private set

    /** The key of the dragged one, and how far it is from its place. */
    var dragged by mutableStateOf<String?>(null)
        private set

    var shift by mutableFloatStateOf(0f)
        private set

    fun start(key: String) {
        dragged = key
        shift = 0f
    }

    fun drag(by: Float) {
        shift += by
        val from = rows.indexOfFirst { it.key == dragged }
        val visible = list.layoutInfo.visibleItemsInfo
        val item = visible.find { it.key == dragged } ?: return
        // The list still has the order before the last step.
        if (item.index != from + heads()) return
        val middle = item.offset + shift.toInt() + item.size / 2
        val other = visible.find { it.key != dragged && middle in it.offset..<it.offset + it.size } ?: return
        val to = other.index - heads()
        if (to !in rows.indices) return
        rows = rows.toMutableList().apply { add(to, removeAt(from)) }
        shift += if (to > from) item.offset - (other.offset + other.size - item.size) else item.offset - other.offset
    }

    /** Where it is now. */
    fun end(): Int {
        val place = rows.indexOfFirst { it.key == dragged }
        dragged = null
        shift = 0f
        return place
    }
}

/** The videos of a playlist. */
@Composable
fun PlaylistPage(curiosa: Curiosa, page: Page.Playlist, below: PaddingValues, onBack: () -> Unit) {
    val playlist = remember(page) { curiosa.playlist(page.id) }
    val content by playlist.page.collectAsStateWithLifecycle()
    val changes by curiosa.changes.collectAsStateWithLifecycle()
    LaunchedEffect(changes) { playlist.refresh() }
    var isNaming by rememberSaveable { mutableStateOf(false) }
    var isAsking by rememberSaveable { mutableStateOf(false) }
    val now = content
    Column(Modifier.fillMaxSize()) {
        TopBar(now?.view?.name.orEmpty(), onBack)
        if (now == null) return@Column
        val list = rememberLazyListState()
        val heads = if (now.view.hidden == null) 1 else 2
        val order = remember(now.rows) { Order(now.rows, list) { heads } }
        LaunchedEffect(list, now) {
            snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
                .collect { if (now.view.waits && it >= now.rows.size - 5) playlist.more() }
        }
        LazyColumn(Modifier.fillMaxSize(), list, contentPadding = below) {
            item("head") {
                Column {
                    Muted(now.view.facts, Modifier.padding(horizontal = EDGE))
                    FlowRow(
                        Modifier.padding(start = EDGE, top = 8.dp, end = 4.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (now.rows.any { it.gone == null }) {
                            BigButton(labels.playAll) { playlist.play(shuffled = false) }
                            LinkButton(labels.shuffle) { playlist.play(shuffled = true) }
                            LinkButton(labels.downloadAll, onClick = playlist::downloadAll)
                        }
                    }
                    // The one for later always stays.
                    if (now.view.isOwn) {
                        // Their words start where the others do.
                        Row(Modifier.padding(start = 4.dp, bottom = 8.dp)) {
                            LinkButton(labels.rename) { isNaming = true }
                            LinkButton(labels.deleteAsk) { isAsking = true }
                        }
                    }
                }
            }
            now.view.hidden?.let { item("hidden") { Notice(it) } }
            itemsIndexed(order.rows, { _, row -> row.key }) { place, row ->
                val isDragged = order.dragged == row.key
                val move = { to: Int ->
                    playlist.move(row.video, to)
                    true
                }
                Surface(
                    (if (isDragged) Modifier.zIndex(1f).graphicsLayer { translationY = order.shift }
                        else Modifier.animateItem())
                        .semantics {
                            customActions =
                                listOfNotNull(
                                    CustomAccessibilityAction(labels.dragHandleUp) { move(place - 1) }
                                        .takeIf { place > 0 },
                                    CustomAccessibilityAction(labels.dragHandleDown) { move(place + 1) }
                                        .takeIf { place < order.rows.lastIndex },
                                )
                        },
                    color =
                        if (isDragged) MaterialTheme.colorScheme.surfaceContainer
                        else MaterialTheme.colorScheme.background,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(
                            Modifier.size(40.dp, 88.dp).pointerInput(order, row.key) {
                                detectDragGestures(
                                    onDragStart = { order.start(row.key) },
                                    onDragEnd = { playlist.move(row.video, order.end()) },
                                    onDragCancel = { order.end() },
                                ) { change, by ->
                                    change.consume()
                                    order.drag(by.y)
                                }
                            },
                            Alignment.Center,
                        ) {
                            Icon(
                                painterResource(R.drawable.drag_indicator),
                                labels.dragHandle,
                                Modifier.size(22.dp),
                                MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        PlaylistVideo(row, Modifier.weight(1f)) {
                            curiosa.player.open(row.video.site, row.video.id)
                        }
                        IconAction(R.drawable.close, labels.remove, size = 20.dp) { playlist.remove(row.video) }
                    }
                }
            }
            val help =
                when {
                    now.rows.isEmpty() && now.view.hidden == null -> labels.playlistEmpty
                    now.rows.size > 1 -> labels.playlistDrag
                    else -> null
                }
            help?.let { item("help") { Muted(it, Modifier.padding(EDGE)) } }
        }
    }
    if (isNaming) NameDialog(now?.view?.name.orEmpty(), labels.rename, { isNaming = false }, playlist::rename)
    if (isAsking) {
        Question(labels.deletePlaylistQuestion, labels.deletePlaylist, { isAsking = false }) {
            playlist.delete()
            onBack()
        }
    }
}

@Composable
private fun PlaylistVideo(row: PlaylistLine, modifier: Modifier, onOpen: (VideoRow) -> Unit) {
    val gone = row.gone
    VideoLine(
        row.video,
        if (gone == null) modifier else modifier.alpha(0.6f),
        { gone?.let { Muted(it) } },
    ) {
        onOpen(row.video)
    }
}
