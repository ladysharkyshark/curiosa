@file:OptIn(UnstableApi::class)

package io.github.ladysharkyshark.curiosa.ui

import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.PlayerSurface
import io.github.ladysharkyshark.curiosa.OpenVideo
import io.github.ladysharkyshark.curiosa.Picture
import io.github.ladysharkyshark.curiosa.Playing
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.SPEEDS
import io.github.ladysharkyshark.curiosa.core.State
import io.github.ladysharkyshark.curiosa.core.WatchView
import io.github.ladysharkyshark.curiosa.core.automaticNow
import io.github.ladysharkyshark.curiosa.core.speedName
import io.github.ladysharkyshark.curiosa.labels
import java.util.Locale
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay

private const val SKIP = 10_000L

/** Behind the controls, so that they can be read on a bright picture. */
private val shade = Color.Black.copy(alpha = 0.55f)

/** The picture, and what lies over it. */
@Composable
fun BoxScope.VideoBox(
    video: OpenVideo,
    page: WatchView,
    playing: Playing,
    hasControls: Boolean,
    isFull: Boolean,
    onSmaller: () -> Unit,
    onFull: (Boolean) -> Unit,
) {
    PlayerSurface(video.player, Modifier.align(Alignment.Center).aspectRatio(playing.shape))
    if (!playing.hasPicture) {
        PictureView(Picture.Video(video.site, video.id), Modifier.matchParentSize())
    }
    Text(
        playing.words,
        Modifier.align(Alignment.BottomCenter)
            .padding(horizontal = 24.dp, vertical = if (hasControls) 20.dp else 4.dp)
            .background(if (playing.words.isEmpty()) Color.Transparent else shade)
            .padding(horizontal = 6.dp),
        color = Color.White,
        textAlign = TextAlign.Center,
        style =
            if (hasControls) MaterialTheme.typography.titleMedium else MaterialTheme.typography.labelSmall,
    )
    if (!hasControls) return
    // Above a page, the video already is where nothing covers it.
    val inside = if (isFull) Modifier.safeDrawingPadding() else Modifier
    CompositionLocalProvider(LocalContentColor provides Color.White) {
        when (val state = page.state) {
            is State.Problem -> Message(state.words, labels.tryAgain, video::reload)
            is State.Hidden -> Message(state.words, labels.watchAnyway, video::watchAnyway)
            State.Loading ->
                // A short that goes on here plays already.
                if (!playing.wanted || !playing.hasPicture) {
                    CircularProgressIndicator(Modifier.align(Alignment.Center).size(48.dp))
                }
            State.Ready -> Controls(video, page, playing, isFull, onSmaller, onFull)
        }
        if (page.state != State.Ready) {
            IconAction(
                R.drawable.down,
                labels.makeSmaller,
                Modifier.align(Alignment.TopStart).then(inside),
                onClick = onSmaller,
            )
        }
    }
}

/** What to say over a picture, if it can't play. */
@Composable
fun BoxScope.Message(words: String, button: String, onClick: () -> Unit) {
    Column(
        Modifier.matchParentSize().background(Color.Black.copy(alpha = 0.75f)).padding(horizontal = 40.dp),
        Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Text(words, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyLarge)
        BigButton(button, onClick = onClick)
    }
}

@Composable
private fun BoxScope.Controls(
    video: OpenVideo,
    page: WatchView,
    playing: Playing,
    isFull: Boolean,
    onSmaller: () -> Unit,
    onFull: (Boolean) -> Unit,
) {
    val carried by video.carried.collectAsStateWithLifecycle()
    val hasNext by video.hasNext.collectAsStateWithLifecycle()
    var isVisible by remember(video) { mutableStateOf(true) }
    var isMenuOpen by remember { mutableStateOf(false) }
    // Counts what someone does with them, because each time starts the wait again.
    var uses by remember { mutableIntStateOf(0) }
    var isSliding by remember { mutableStateOf(false) }
    val plays = playing.wanted && !playing.hasEnded
    LaunchedEffect(isVisible, uses, plays, isSliding, isMenuOpen) {
        if (isVisible && plays && !isSliding && !isMenuOpen) {
            delay(3.seconds)
            isVisible = false
        }
    }
    val use = { action: () -> Unit ->
        uses += 1
        action()
    }
    Box(
        Modifier.matchParentSize()
            // For the test.
            .testTag(if (playing.hasPicture) "playing" else "waiting")
            .pointerInput(video) {
                detectTapGestures(
                    onDoubleTap = { place ->
                        when {
                            place.x < size.width / 3f -> video.skip(-SKIP)
                            place.x > size.width * 2 / 3f -> video.skip(SKIP)
                            else -> video.togglePlay()
                        }
                    }
                ) {
                    isVisible = !isVisible
                }
            }
            .semantics {
                contentDescription = labels.video
                onClick(if (isVisible) labels.hideControls else labels.showControls) {
                    isVisible = !isVisible
                    true
                }
            }
    )
    AnimatedVisibility(isVisible, Modifier.matchParentSize(), fadeIn(), fadeOut()) {
        Box(
            Modifier.fillMaxSize()
                .background(shade)
                .then(if (isFull) Modifier.safeDrawingPadding() else Modifier)
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                IconAction(R.drawable.down, labels.makeSmaller, onClick = onSmaller)
                Text(
                    if (isFull) page.title else "",
                    Modifier.weight(1f).padding(horizontal = 8.dp),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleMedium,
                )
                IconAction(R.drawable.tune, labels.playerMenu) { isMenuOpen = true }
            }
            Row(
                Modifier.align(Alignment.Center),
                Arrangement.spacedBy(28.dp),
                Alignment.CenterVertically,
            ) {
                IconAction(R.drawable.replay_10, labels.tenSecondsBack, size = 34.dp) {
                    use { video.skip(-SKIP) }
                }
                Box(Modifier.size(56.dp), Alignment.Center) {
                    if (playing.isWaiting) CircularProgressIndicator(Modifier.size(44.dp))
                    else {
                        IconAction(
                            if (plays) R.drawable.pause else R.drawable.play,
                            if (plays) labels.pause else labels.play,
                            size = 48.dp,
                        ) {
                            use(video::togglePlay)
                        }
                    }
                }
                IconAction(R.drawable.forward_10, labels.tenSecondsForward, size = 34.dp) {
                    use { video.skip(SKIP) }
                }
            }
            Row(
                Modifier.align(Alignment.BottomCenter).padding(start = EDGE),
                Arrangement.spacedBy(10.dp),
                Alignment.CenterVertically,
            ) {
                Seeker(video, playing.length, Modifier.weight(1f)) { isSliding = it }
                if (hasNext) IconAction(R.drawable.skip_next, labels.nextVideo, onClick = video::next)
                if (isFull) {
                    IconAction(R.drawable.leave_fullscreen, labels.leaveFullscreen) { onFull(false) }
                } else {
                    IconAction(R.drawable.fullscreen, labels.fullscreen) { onFull(true) }
                }
            }
        }
    }
    carried?.let {
        Row(
            Modifier.align(Alignment.BottomStart).padding(start = EDGE, bottom = 52.dp).background(shade),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(it, Modifier.padding(start = 8.dp), style = MaterialTheme.typography.titleSmall)
            LinkButton(labels.startOver) { video.seek(0) }
        }
    }
    if (isMenuOpen) Menu(video, page, playing) { isMenuOpen = false }
}

@Composable
private fun Seeker(video: OpenVideo, length: Long, modifier: Modifier, onSlide: (Boolean) -> Unit) {
    val position by video.position.collectAsStateWithLifecycle()
    var chosen by remember { mutableStateOf<Long?>(null) }
    Row(modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Text(clock(chosen ?: position), style = MaterialTheme.typography.labelLarge)
        PositionSlider(video, length, Modifier.weight(1f)) {
            chosen = it
            onSlide(it != null)
        }
        Text(clock(length), style = MaterialTheme.typography.labelLarge)
    }
}

/** Where the video is, to go to another place. While someone slides, it says where they are. */
@Composable
fun PositionSlider(
    video: OpenVideo,
    length: Long,
    modifier: Modifier,
    isVisible: Boolean = true,
    onSlide: (Long?) -> Unit,
) {
    val position by video.position.collectAsStateWithLifecycle()
    var chosen by remember(video) { mutableFloatStateOf(-1f) }
    val shown = if (chosen >= 0) (chosen * length).toLong() else position
    val state = remember { SliderState() }
    val part = if (length > 0) (shown.toFloat() / length).coerceIn(0f, 1f) else 0f
    SideEffect { state.value = part }
    Slider(
        state,
        onValueChange = {
            chosen = it
            onSlide((it * length).toLong())
        },
        modifier =
            modifier.semantics {
                contentDescription = labels.position
                stateDescription = clock(shown)
            },
        enabled = length > 0,
        onValueChangeFinished = {
            video.seek((chosen * length).toLong())
            chosen = -1f
            onSlide(null)
        },
        // Thin, as on Linux.
        thumb = {
            val color = if (isVisible) MaterialTheme.colorScheme.primary else Color.Transparent
            Box(Modifier.size(14.dp).background(color, CircleShape))
        },
        track = { if (isVisible) ProgressLine(it.value, height = 4.dp) else Box(Modifier.fillMaxWidth()) },
    )
}

/** Such as 4:07 or 1:04:07. */
fun clock(milliseconds: Long): String {
    val seconds = milliseconds / 1000
    val (hours, minutes) = seconds / 3600 to seconds / 60 % 60
    return if (hours > 0) String.format(Locale.ROOT, "%d:%02d:%02d", hours, minutes, seconds % 60)
    else String.format(Locale.ROOT, "%d:%02d", minutes, seconds % 60)
}

@Composable
private fun Menu(video: OpenVideo, page: WatchView, playing: Playing, onClose: () -> Unit) {
    Sheet(onClose) {
        MenuHeading(labels.quality)
        for (quality in page.qualities) {
            val isChosen = quality.stream?.toInt() == playing.stream
            val isAutomatic = isChosen && playing.height > 0 && quality.automatic
            ChoiceLine(if (isAutomatic) automaticNow(quality.name, playing.height.toUInt()) else quality.name, isChosen) {
                onClose()
                video.choose(quality.stream)
            }
        }
        if (playing.subtitles.isNotEmpty()) {
            MenuHeading(labels.subtitles)
            ChoiceLine(labels.off, playing.subtitles.none { it.isOn }) {
                onClose()
                video.setSubtitles(null)
            }
            for (choice in playing.subtitles) {
                ChoiceLine(choice.name, choice.isOn) {
                    onClose()
                    video.setSubtitles(choice)
                }
            }
        }
        MenuHeading(labels.speed)
        for (speed in SPEEDS) {
            ChoiceLine(speedName(speed), speed == playing.speed) {
                onClose()
                video.setSpeed(speed)
            }
        }
    }
}

@Composable
private fun MenuHeading(words: String) {
    Text(
        words,
        Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.titleSmall,
    )
}
