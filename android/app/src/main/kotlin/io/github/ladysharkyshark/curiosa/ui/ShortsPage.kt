@file:OptIn(UnstableApi::class)

package io.github.ladysharkyshark.curiosa.ui

import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.PlayerSurface
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.OpenShorts
import io.github.ladysharkyshark.curiosa.OpenVideo
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.ShortsPage
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.core.State
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page
import io.github.ladysharkyshark.curiosa.picture

/** Short videos to swipe through. The visible one plays again and again. */
@Composable
fun ShortsPage(curiosa: Curiosa, onOpen: (Page) -> Unit) {
    val shorts = remember { curiosa.shorts() }
    val page by shorts.page.collectAsStateWithLifecycle()
    val player by curiosa.player.open.collectAsStateWithLifecycle()
    val isCovered by curiosa.player.isLarge.collectAsStateWithLifecycle()
    // Only one video plays, so a small one closes.
    LaunchedEffect(player, isCovered) { if (player != null && !isCovered) curiosa.player.close() }
    LifecycleStartEffect(shorts, isCovered) {
        if (isCovered) shorts.stop() else shorts.start()
        onStopOrDispose { shorts.stop() }
    }
    CompositionLocalProvider(LocalContentColor provides Color.White) {
        Box(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding()) {
            page?.let { Shorts(curiosa, shorts, it, onOpen) }
        }
    }
}

@Composable
private fun Shorts(curiosa: Curiosa, shorts: OpenShorts, page: ShortsPage, onOpen: (Page) -> Unit) {
    val rows = page.rows
    // The last page says what comes, or that nothing does.
    val pager = rememberPagerState { rows.size + 1 }
    val shown = rows.getOrNull(pager.settledPage)
    LaunchedEffect(shorts, shown?.site, shown?.id) { shorts.show(shown) }
    val video by shorts.video.collectAsStateWithLifecycle()
    VerticalPager(
        pager,
        Modifier.fillMaxSize(),
        // The end is another one each time, or the pager would stay there when new ones come before it.
        key = { place -> rows.getOrNull(place)?.let { "${it.site} ${it.id}" } ?: "end ${rows.size}" },
    ) { place ->
        val row = rows.getOrNull(place)
        val open = video?.takeIf { it.site == row?.site && it.id == row.id }
        // Otherwise the pager would put them below each other.
        Box(Modifier.fillMaxSize()) {
            when {
                row == null -> End(shorts, page, onOpen)
                open == null -> Waiting(row)
                else -> Short(curiosa, shorts, open, row, onOpen)
            }
            // Later ones have it no more, because it covers a part of them.
            val invitation = page.view.notes.find { it.action == NoteAction.FindNiches }
            if (place == 0 && row != null && invitation != null) {
                CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    NoteView(invitation) { onOpen(Page.Niches) }
                }
            }
        }
    }
}

/** What is behind the last short. */
@Composable
private fun End(shorts: OpenShorts, page: ShortsPage, onOpen: (Page) -> Unit) {
    Column(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(EDGE),
        Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
            for (note in page.view.notes) {
                NoteView(note) {
                    if (it is NoteAction.Retry) shorts.retry(it.site) else onOpen(Page.Niches)
                }
            }
            Text(page.view.end, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyLarge)
        }
    }
}

/** One that comes next, while someone swipes. */
@Composable
private fun Waiting(row: VideoRow) {
    Box(Modifier.fillMaxSize()) {
        PictureView(row.picture, Modifier.matchParentSize())
        Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().background(shade).padding(EDGE)) {
            Text(row.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Text(row.facts, maxLines = 1, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** Behind words, so that they can be read on a bright picture. */
private val shade =
    Brush.verticalGradient(listOf(0f, 0.6f, 0.8f).map { Color.Black.copy(alpha = it) })
private val shadow = Shadow(Color.Black, blurRadius = 8f)

@Composable
private fun Short(
    curiosa: Curiosa,
    shorts: OpenShorts,
    video: OpenVideo,
    row: VideoRow,
    onOpen: (Page) -> Unit,
) {
    val page by video.page.collectAsStateWithLifecycle()
    val playing by video.playing.collectAsStateWithLifecycle()
    val plays = playing.wanted && !playing.hasEnded
    Box(
        Modifier.fillMaxSize()
            // For the test.
            .testTag(if (playing.hasPicture) "playing short" else "waiting short")
            .then(if (plays) Modifier.keepScreenOn() else Modifier)
            .semantics { contentDescription = labels.video }
            .clickable(
                interactionSource = null,
                indication = null,
                onClickLabel = if (plays) labels.pause else labels.play,
                onClick = video::togglePlay,
            ),
        Alignment.Center,
    ) {
        PlayerSurface(video.player, Modifier.aspectRatio(playing.shape))
        if (!playing.hasPicture) PictureView(row.picture, Modifier.matchParentSize())
        when (val state = page.state) {
            is State.Problem -> Message(state.words, labels.tryAgain, video::reload)
            is State.Hidden -> Message(state.words, labels.watchAnyway, video::watchAnyway)
            State.Loading -> CircularProgressIndicator(Modifier.size(48.dp))
            State.Ready ->
                if (playing.isWaiting) CircularProgressIndicator(Modifier.size(48.dp))
                else if (playing.hasPicture && !plays) {
                    Icon(painterResource(R.drawable.play), null, Modifier.size(72.dp))
                }
        }
        About(curiosa, shorts, video, onOpen)
    }
}

/** The words and buttons over a short. */
@Composable
private fun BoxScope.About(
    curiosa: Curiosa,
    shorts: OpenShorts,
    video: OpenVideo,
    onOpen: (Page) -> Unit,
) {
    val page by video.page.collectAsStateWithLifecycle()
    val playing by video.playing.collectAsStateWithLifecycle()
    var sought by remember(video) { mutableStateOf<Long?>(null) }
    val isMuted by shorts.isMuted.collectAsStateWithLifecycle()
    var choosesNiches by rememberSaveable(video.id) { mutableStateOf(false) }
    if (choosesNiches) {
        NicheSheet(page.niches, { choosesNiches = false }, onOpen) { shorts.follow(video, it) }
    }
    val actions = videoActions(curiosa, video, page, labels.playlistButton)
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth()) {
        Column(Modifier.align(Alignment.End).padding(end = 4.dp)) {
            for (action in actions) ShortButton(action)
            val (icon, words) =
                if (isMuted) R.drawable.mute to labels.muteOff else R.drawable.volume to labels.mute
            ShortButton(VideoAction(icon, words) { shorts.setMuted(!isMuted) })
        }
        Column(
            Modifier.fillMaxWidth()
                .background(shade)
                .clickable(onClickLabel = labels.shortMore) {
                    curiosa.player.openShort(video.site, video.id, shorts.handOver())
                }
                .padding(EDGE, 12.dp),
            Arrangement.spacedBy(4.dp),
        ) {
            page.creator?.let { creator ->
                Row(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        creator.name,
                        Modifier.weight(1f, fill = false)
                            .clickable { onOpen(creator.page()) }
                            .padding(vertical = 12.dp),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    if (page.canSubscribe) SubscribeButton(page.subscribed, onChange = video::subscribe)
                }
            }
            Text(
                page.title,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyLarge,
            )
            if (page.niches.isNotEmpty()) NicheNames(page.niches) { choosesNiches = true }
            page.told?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Text(
                labels.shortMore,
                color = MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.titleSmall,
            )
        }
        // Not at the sides, where a swipe goes back.
        PositionSlider(
            video,
            playing.length,
            Modifier.background(Color.Black.copy(alpha = 0.8f)).padding(horizontal = EDGE).height(32.dp),
        ) {
            sought = it
        }
    }
    sought?.let {
        Text(
            "${clock(it)} / ${clock(playing.length)}",
            Modifier.align(Alignment.Center).background(Color.Black.copy(alpha = 0.6f)).padding(12.dp, 6.dp),
            style = MaterialTheme.typography.headlineSmall,
        )
    }
}

/** A picture with words below it. */
@Composable
private fun ShortButton(action: VideoAction) {
    val color =
        when {
            action.isOn -> MaterialTheme.colorScheme.primary
            action.works -> Color.White
            else -> Color.White.copy(alpha = 0.6f)
        }
    Column(
        Modifier.width(84.dp)
            .clickable(enabled = action.works, role = Role.Button, onClick = action.onClick)
            .heightIn(min = 56.dp)
            .padding(vertical = 6.dp),
        Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Icon(
            painterResource(action.icon),
            null,
            Modifier.background(Color.Black.copy(alpha = 0.5f), CircleShape).padding(8.dp).size(24.dp),
            color,
        )
        Text(
            action.words,
            color = color,
            maxLines = 2,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.labelMedium.copy(shadow = shadow),
        )
    }
}
