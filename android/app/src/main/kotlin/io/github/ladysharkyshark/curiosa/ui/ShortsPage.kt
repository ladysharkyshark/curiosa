@file:OptIn(UnstableApi::class)

package io.github.ladysharkyshark.curiosa.ui

import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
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
import io.github.ladysharkyshark.curiosa.core.Note
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.core.State
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page
import io.github.ladysharkyshark.curiosa.picture
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay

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
            // Later ones have it no more, because it covers a part of them.
            val invitation = page.view.notes.find { it.action == NoteAction.FindNiches && place == 0 }
            when {
                row == null -> End(shorts, page, onOpen)
                open == null -> {
                    Waiting(row)
                    invitation?.let { Invitation(it, onOpen) }
                }
                else -> Short(curiosa, shorts, open, row, invitation, onOpen)
            }
        }
    }
}

@Composable
private fun Invitation(note: Note, onOpen: (Page) -> Unit) {
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
        NoteView(note) { onOpen(Page.Niches) }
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
    invitation: Note?,
    onOpen: (Page) -> Unit,
) {
    val page by video.page.collectAsStateWithLifecycle()
    val playing by video.playing.collectAsStateWithLifecycle()
    val plays = playing.wanted && !playing.hasEnded
    // The words and buttons fade out, because they cover the video.
    var isShown by remember(video) { mutableStateOf(true) }
    var isMenuOpen by remember(video) { mutableStateOf(false) }
    // Counts what someone does with them, because each time starts the wait again.
    var uses by remember(video) { mutableIntStateOf(0) }
    val stays = !plays || !playing.hasPicture || page.state != State.Ready
    LaunchedEffect(video, stays, page.told) { if (stays || page.told != null) isShown = true }
    LaunchedEffect(video, isShown, isMenuOpen, uses, stays, page.told) {
        // An open menu waits until someone chose something.
        if (isShown && !stays && (!isMenuOpen || uses > 0)) {
            delay(3.seconds)
            isShown = false
            isMenuOpen = false
        }
    }
    Box(
        Modifier.fillMaxSize()
            // For the test.
            .testTag(if (playing.hasPicture) "playing short" else "waiting short")
            .then(if (plays) Modifier.keepScreenOn() else Modifier)
            .semantics { contentDescription = labels.video }
            .clickable(
                interactionSource = null,
                indication = null,
                onClickLabel =
                    when {
                        !isShown -> labels.showControls
                        isMenuOpen -> labels.hideOptions
                        plays -> labels.pause
                        else -> labels.play
                    },
            ) {
                when {
                    !isShown -> isShown = true
                    isMenuOpen -> isMenuOpen = false
                    else -> video.togglePlay()
                }
            },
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
        invitation?.let {
            AnimatedVisibility(isShown, Modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
                Invitation(it, onOpen)
            }
        }
        About(
            curiosa,
            shorts,
            video,
            isShown,
            isMenuOpen,
            {
                isMenuOpen = it
                uses = 0
            },
            { uses += 1 },
            onOpen,
        )
    }
}

/** The words and buttons over a short. */
@Composable
private fun BoxScope.About(
    curiosa: Curiosa,
    shorts: OpenShorts,
    video: OpenVideo,
    isShown: Boolean,
    isMenuOpen: Boolean,
    onMenu: (Boolean) -> Unit,
    onUse: () -> Unit,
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
    AnimatedVisibility(isShown, Modifier.align(Alignment.BottomCenter), fadeIn(), fadeOut()) {
        Column(Modifier.fillMaxWidth()) {
            Column(Modifier.align(Alignment.End).padding(end = 4.dp), horizontalAlignment = Alignment.End) {
                if (isMenuOpen) {
                    for (action in actions) ShortButton(action, onUse)
                    val (icon, words) =
                        if (isMuted) R.drawable.mute to labels.muteOff else R.drawable.volume to labels.mute
                    ShortButton(VideoAction(icon, words) { shorts.setMuted(!isMuted) }, onUse)
                }
                MenuButton(isMenuOpen) { onMenu(!isMenuOpen) }
            }
            Column(
                Modifier.fillMaxWidth()
                    .background(shade)
                    .clickable(onClickLabel = labels.shortMore) {
                        curiosa.player.openShort(video.site, video.id, shorts.handOver())
                    }
                    .padding(start = EDGE, end = EDGE, bottom = LINE)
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
                        if (page.canSubscribe) {
                            SmallSubscribe(page.subscribed) {
                                onUse()
                                video.subscribe(it)
                            }
                        }
                    }
                }
                Text(
                    page.title,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyLarge,
                )
                if (page.niches.isNotEmpty()) NicheNames(page.niches) { choosesNiches = true }
                page.told?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
    }
    PositionLine(video, playing.length, Modifier.align(Alignment.BottomCenter)) { sought = it }
    sought?.let {
        Text(
            "${clock(it)} / ${clock(playing.length)}",
            Modifier.align(Alignment.Center).background(Color.Black.copy(alpha = 0.6f)).padding(12.dp, 6.dp),
            style = MaterialTheme.typography.headlineSmall,
        )
    }
}

/** How high the part is where someone can touch the line. */
private val LINE = 24.dp

/** Where the short is. It is thin until someone touches it, so that it covers little. */
@Composable
private fun PositionLine(video: OpenVideo, length: Long, modifier: Modifier, onSlide: (Long?) -> Unit) {
    val position by video.position.collectAsStateWithLifecycle()
    var isTouched by remember(video) { mutableStateOf(false) }
    Box(
        // The slider would also take touches above it.
        modifier.fillMaxWidth().height(LINE).clipToBounds().pointerInput(video) {
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                isTouched = true
                try {
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Final)
                    } while (event.changes.any { it.pressed })
                } finally {
                    isTouched = false
                }
            }
        }
    ) {
        // Not at the sides, where a swipe goes back.
        PositionSlider(
            video,
            length,
            Modifier.padding(horizontal = EDGE).height(LINE),
            isVisible = isTouched,
            onSlide = onSlide,
        )
        if (!isTouched) {
            val part = if (length > 0) position.toFloat() / length else 0f
            ProgressLine(part, Modifier.align(Alignment.BottomCenter), height = 3.dp)
        }
    }
}

/** Shows the buttons that would cover too much of the video. */
@Composable
private fun MenuButton(isOpen: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.width(84.dp).height(56.dp).clickable(role = Role.Button, onClick = onClick),
        Alignment.Center,
    ) {
        Icon(
            painterResource(if (isOpen) R.drawable.close else R.drawable.more),
            if (isOpen) labels.hideOptions else labels.showOptions,
            Modifier.background(Color.Black.copy(alpha = if (isOpen) 0.5f else 0.22f), CircleShape)
                .padding(8.dp)
                .size(24.dp),
            Color.White.copy(alpha = if (isOpen) 1f else 0.8f),
        )
    }
}

/** The usual one covers too much. */
@Composable
private fun SmallSubscribe(isSubscribed: Boolean, onChange: (Boolean) -> Unit) {
    val color = if (isSubscribed) Color.White else MaterialTheme.colorScheme.primary
    Box(
        Modifier.height(48.dp).clickable(role = Role.Button) { onChange(!isSubscribed) },
        Alignment.Center,
    ) {
        Text(
            if (isSubscribed) labels.subscribed else labels.subscribe,
            Modifier.border(1.5.dp, color).padding(horizontal = 9.dp, vertical = 3.dp),
            color,
            maxLines = 1,
            style = MaterialTheme.typography.labelLarge,
        )
    }
}

/** A picture with words below it. */
@Composable
private fun ShortButton(action: VideoAction, onUse: () -> Unit) {
    val color =
        when {
            action.isOn -> MaterialTheme.colorScheme.primary
            action.works -> Color.White
            else -> Color.White.copy(alpha = 0.6f)
        }
    Column(
        Modifier.width(84.dp)
            .clickable(enabled = action.works, role = Role.Button) {
                onUse()
                action.onClick()
            }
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
