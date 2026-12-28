package io.github.ladysharkyshark.curiosa.ui

import android.content.pm.ActivityInfo
import android.graphics.Rect
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.AnchoredDraggableDefaults
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.DraggableAnchors
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.anchoredDraggable
import androidx.compose.foundation.gestures.animateTo
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.core.State
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.OpenVideo
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.labels
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

private enum class Place {
    Large,
    Small,
    Closed,
}

/** How the player moves between large and small. */
private val move = tween<Float>(280)

/** How far a back gesture makes the video smaller before the finger is lifted. */
private const val BACK_PREVIEW = 0.25f

/** The highest a tall video gets above its page. */
private const val TALLEST = 0.6f

/**
 * The open video over everything else: with its page, small at the bottom, or on the whole screen. The
 * picture always stays the same view, so it never stops when that changes.
 */
@Composable
fun PlayerLayer(
    curiosa: Curiosa,
    video: OpenVideo,
    isSmallWindow: StateFlow<Boolean>,
    videoPlace: MutableStateFlow<Rect?>,
    onOpen: (Page) -> Unit,
) {
    val isLarge by curiosa.player.isLarge.collectAsStateWithLifecycle()
    val isWindow by isSmallWindow.collectAsStateWithLifecycle()
    val playing by video.playing.collectAsStateWithLifecycle()
    val page by video.page.collectAsStateWithLifecycle()
    var wantsFull by remember { mutableStateOf(false) }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val density = LocalDensity.current
        val height = constraints.maxHeight
        val bottom = WindowInsets.navigationBars.getBottom(density)
        val smallHeight = with(density) { SMALL_PLAYER.roundToPx() }
        val bar = with(density) { BAR.roundToPx() }
        val anchors =
            remember(height, bottom, smallHeight, bar) {
                DraggableAnchors {
                    Place.Large at 0f
                    Place.Small at (height - bottom - bar - smallHeight).toFloat()
                    Place.Closed at height.toFloat()
                }
            }
        val sheet = remember { AnchoredDraggableState(Place.Closed, anchors) }
        LaunchedEffect(anchors) { sheet.updateAnchors(anchors, if (isLarge) Place.Large else Place.Small) }
        LaunchedEffect(isLarge) { sheet.animateTo(if (isLarge) Place.Large else Place.Small, move) }
        LaunchedEffect(sheet) {
            snapshotFlow { sheet.settledValue }
                .drop(1)
                .collect {
                    when (it) {
                        Place.Large -> curiosa.player.setLarge(true)
                        Place.Small -> curiosa.player.setLarge(false)
                        Place.Closed -> curiosa.player.close()
                    }
                }
        }

        val isLying = maxWidth > maxHeight && maxHeight < 500.dp
        val isFull = !isWindow && isLarge && (wantsFull || isLying)
        val isAlone = isWindow || isFull
        FullScreen(isFull, wantsFull, playing.shape)
        if (!isLarge && wantsFull) wantsFull = false

        /** 0 is large, and 1 is small. */
        val smallness = {
            val end = anchors.positionOf(Place.Small)
            if (isAlone || end <= 0f) 0f else (sheet.offset / end).coerceIn(0f, 1f)
        }
        val isMostlyLarge by remember(isAlone, anchors) { derivedStateOf { smallness() < 0.5f } }
        val isDown by remember(isAlone, anchors) { derivedStateOf { smallness() == 1f } }

        val scope = rememberCoroutineScope()
        val goSmall: () -> Unit = {
            wantsFull = false
            curiosa.player.setLarge(false)
        }
        val goLarge = { curiosa.player.setLarge(true) }
        PredictiveBackHandler(isLarge && !isWindow) { gesture ->
            val end = anchors.positionOf(Place.Small)
            try {
                gesture.collect {
                    val place = end * BACK_PREVIEW * it.progress
                    if (!isFull) sheet.anchoredDrag { dragTo(place) }
                }
                if (wantsFull) wantsFull = false else goSmall()
            } catch (cancelled: CancellationException) {
                scope.launch { sheet.animateTo(Place.Large, move) }
                throw cancelled
            }
        }

        val fling = AnchoredDraggableDefaults.flingBehavior(sheet, animationSpec = move)
        val drag = Modifier.anchoredDraggable(sheet, Orientation.Vertical, !isAlone, flingBehavior = fling)
        val top = WindowInsets.statusBars.getTop(density)
        val shape by rememberUpdatedState(playing.shape)

        Layout(
            content = {
                Box(
                    drag
                        .background(Color.Black)
                        .clipToBounds()
                        .onGloballyPositioned {
                            val place = it.boundsInWindow()
                            videoPlace.value =
                                Rect(
                                    place.left.roundToInt(),
                                    place.top.roundToInt(),
                                    place.right.roundToInt(),
                                    place.bottom.roundToInt(),
                                )
                        }
                        .then(if (playing.wanted) Modifier.keepScreenOn() else Modifier)
                        // Large, it has controls that react to a tap.
                        .then(
                            if (isMostlyLarge) Modifier
                            else Modifier.clickable(onClickLabel = labels.showVideo) { goLarge() }
                        )
                ) {
                    VideoBox(
                        video,
                        page,
                        playing,
                        hasControls = !isWindow && isMostlyLarge,
                        isFull = isFull,
                        onSmaller = goSmall,
                        onFull = { full ->
                            // A phone that lies on its side has no room for the page.
                            if (!full && !wantsFull) goSmall()
                            wantsFull = full
                        },
                    )
                }
                Box(
                    Modifier.graphicsLayer { alpha = (1 - smallness() * 2).coerceAtLeast(0f) }
                        .then(if (isMostlyLarge) Modifier else Modifier.clearAndSetSemantics {})
                ) {
                    if (!isAlone && !isDown) VideoPage(curiosa, video, page, onOpen)
                }
                Box(
                    drag.graphicsLayer { alpha = (smallness() * 2 - 1).coerceAtLeast(0f) }
                        .then(if (isMostlyLarge) Modifier.clearAndSetSemantics {} else Modifier)
                ) {
                    if (!isMostlyLarge) SmallPlayer(curiosa, video, page.title.ifEmpty { smallWords(page.state) })
                }
            },
            Modifier.fillMaxSize(),
        ) { (picture, content, small), limits ->
            val part = smallness()
            val offset = if (isAlone) 0 else sheet.offset.roundToInt()
            val width = limits.maxWidth
            // Above the page it starts below Android's bar, and small it fills its own.
            val inset = if (isAlone) 0 else lerp(top, 0, part)
            val largeHeight = minOf(width / shape, limits.maxHeight * TALLEST)
            val videoHeight =
                if (isAlone) limits.maxHeight else lerp(largeHeight, smallHeight.toFloat(), part).roundToInt()
            val smallWidth = minOf(smallHeight * 16f / 9, width / 2f)
            val videoWidth = if (isAlone) width else lerp(width.toFloat(), smallWidth, part).roundToInt()
            val pageHeight = (limits.maxHeight - top - largeHeight.roundToInt()).coerceAtLeast(0)
            val onVideo = picture.measure(Constraints.fixed(videoWidth, videoHeight))
            val onPage = content.measure(Constraints.fixed(width, pageHeight))
            val onSmall = small.measure(Constraints.fixed(width - smallWidth.roundToInt(), smallHeight))
            layout(width, limits.maxHeight) {
                if (!isAlone) onPage.place(0, offset + inset + videoHeight)
                // Also behind the large video, because a finger that moves it up is still on it.
                onSmall.place(smallWidth.roundToInt(), offset)
                onVideo.place(0, offset + inset)
            }
        }
    }
}

/** What the small player says for a video from an address, before the site told its title. */
private fun smallWords(state: State): String =
    if (state is State.Problem) state.words else labels.loading

/** The title and the buttons beside the small video. */
@Composable
private fun SmallPlayer(curiosa: Curiosa, video: OpenVideo, title: String) {
    val playing by video.playing.collectAsStateWithLifecycle()
    val position by video.position.collectAsStateWithLifecycle()
    Box(
        Modifier.fillMaxSize()
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .clickable(onClickLabel = labels.showVideo) { curiosa.player.setLarge(true) }
    ) {
        Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                title,
                Modifier.weight(1f).padding(horizontal = 12.dp),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
            if (playing.wanted && !playing.hasEnded) {
                IconAction(R.drawable.pause, labels.pause, onClick = video::togglePlay)
            } else {
                IconAction(R.drawable.play, labels.play, onClick = video::togglePlay)
            }
            IconAction(R.drawable.close, labels.close, onClick = curiosa.player::close)
        }
        if (playing.length > 0) {
            ProgressLine(
                position.toFloat() / playing.length,
                Modifier.align(Alignment.BottomStart),
                height = 3.dp,
            )
        }
    }
}

/** Hides Android's bars, and turns the screen for wide videos if someone pressed the button. */
@Composable
private fun FullScreen(isFull: Boolean, isWanted: Boolean, shape: Float) {
    val activity = LocalActivity.current ?: return
    DisposableEffect(isFull) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        if (isFull) {
            bars.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) }
    }
    val turns = isFull && isWanted && shape > 1
    DisposableEffect(turns) {
        if (turns) activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        onDispose { activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
    }
}
