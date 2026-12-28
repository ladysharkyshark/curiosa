package io.github.ladysharkyshark.curiosa.ui

import android.widget.ImageView
import androidx.annotation.DrawableRes
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.PlayerSurface
import androidx.media3.ui.compose.SURFACE_TYPE_TEXTURE_VIEW
import coil3.compose.AsyncImage
import io.github.ladysharkyshark.curiosa.Picture
import io.github.ladysharkyshark.curiosa.PlayingPreview
import io.github.ladysharkyshark.curiosa.Previews
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.Note
import io.github.ladysharkyshark.curiosa.core.NoteAction
import io.github.ladysharkyshark.curiosa.core.VideoRow
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.picture

/** The space at both sides of a page. */
val EDGE = 16.dp

@Composable
fun BigButton(
    words: String,
    modifier: Modifier = Modifier,
    isMain: Boolean = true,
    onClick: () -> Unit,
) {
    Button(
        onClick,
        modifier.heightIn(min = 48.dp),
        // Material's buttons are round whatever the theme says.
        shape = MaterialTheme.shapes.small,
        colors =
            if (isMain) ButtonDefaults.buttonColors() else ButtonDefaults.filledTonalButtonColors(),
    ) {
        Text(words, style = MaterialTheme.typography.titleMedium)
    }
}

/** Follows a creator, or stops that. */
@Composable
fun SubscribeButton(isSubscribed: Boolean, modifier: Modifier = Modifier, onChange: (Boolean) -> Unit) {
    BigButton(
        if (isSubscribed) labels.subscribed else labels.subscribe,
        modifier,
        isMain = !isSubscribed,
    ) {
        onChange(!isSubscribed)
    }
}

/** A picture with words, for what someone does with a video. */
@Composable
fun IconWords(
    @DrawableRes icon: Int,
    words: String,
    modifier: Modifier = Modifier,
    isOn: Boolean = false,
    works: Boolean = true,
    onClick: () -> Unit,
) {
    val color =
        when {
            isOn -> MaterialTheme.colorScheme.primary
            works -> MaterialTheme.colorScheme.onSurface
            else -> MaterialTheme.colorScheme.onSurfaceVariant
        }
    TextButton(
        onClick,
        modifier.heightIn(min = 48.dp),
        enabled = works,
        shape = MaterialTheme.shapes.small,
        colors = ButtonDefaults.textButtonColors(contentColor = color, disabledContentColor = color),
        contentPadding = PaddingValues(horizontal = 12.dp),
    ) {
        Icon(painterResource(icon), null, Modifier.size(22.dp))
        Text(words, Modifier.padding(start = 8.dp), style = MaterialTheme.typography.bodyLarge)
    }
}

/** The title of a page that is one of the tabs. */
@Composable
fun TabTitle(title: String, actions: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = EDGE, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            Modifier.weight(1f).semantics { heading() },
            style = MaterialTheme.typography.headlineSmall,
        )
        actions()
    }
}

/** Asks before something is deleted or installed. [onClose] comes last, also after [onYes]. */
@Composable
fun Question(words: String, button: String, onClose: () -> Unit, onYes: () -> Unit) {
    AlertDialog(
        onClose,
        text = { Text(words, style = MaterialTheme.typography.bodyLarge) },
        confirmButton = {
            LinkButton(button) {
                // Closing can throw away what the question is about.
                onYes()
                onClose()
            }
        },
        dismissButton = { LinkButton(labels.cancel, onClick = onClose) },
    )
}

/** Asks for a name. */
@Composable
fun NameDialog(name: String, button: String, onClose: () -> Unit, onDone: (String) -> Unit) {
    val field = remember { TextFieldState(name) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val done = {
        if (field.text.isNotBlank()) {
            onClose()
            onDone(field.text.toString())
        }
    }
    AlertDialog(
        onClose,
        text = {
            Column {
                Text(labels.playlistName, style = MaterialTheme.typography.bodyLarge)
                BasicTextField(
                    field,
                    Modifier.fillMaxWidth()
                        .padding(top = 8.dp)
                        .background(MaterialTheme.colorScheme.background)
                        .padding(12.dp)
                        .focusRequester(focus)
                        .semantics { contentDescription = labels.playlistName },
                    textStyle =
                        MaterialTheme.typography.bodyLarge.copy(MaterialTheme.colorScheme.onSurface),
                    keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                    onKeyboardAction = { done() },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                )
            }
        },
        confirmButton = { LinkButton(button, onClick = done) },
        dismissButton = { LinkButton(labels.cancel, onClick = onClose) },
    )
}

/** Pink words that do something. */
@Composable
fun LinkButton(words: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    TextButton(onClick, modifier, shape = MaterialTheme.shapes.small) {
        Text(words, style = MaterialTheme.typography.titleSmall)
    }
}

@Composable
fun IconAction(
    @DrawableRes icon: Int,
    words: String,
    modifier: Modifier = Modifier,
    size: Dp = 24.dp,
    onClick: () -> Unit,
) {
    IconButton(onClick, modifier.size(48.dp), shape = MaterialTheme.shapes.small) {
        Icon(painterResource(icon), words, Modifier.size(size))
    }
}

/** The bar at the top of a page that is not one of the tabs. */
@Composable
fun TopBar(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().statusBarsPadding().heightIn(min = 56.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconAction(R.drawable.back, labels.back, onClick = onBack)
        Text(
            title,
            Modifier.weight(1f).padding(start = 4.dp).semantics { heading() },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleLarge,
        )
        actions()
    }
}

/** A sentence, with a button if someone can do something about it. */
@Composable
fun Notice(words: String, modifier: Modifier = Modifier, button: String? = null, onClick: () -> Unit = {}) {
    Row(
        modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .heightIn(min = 48.dp)
            .padding(start = EDGE),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(words, Modifier.weight(1f).padding(vertical = 12.dp), style = MaterialTheme.typography.bodyLarge)
        if (button == null) Box(Modifier.width(EDGE)) else LinkButton(button, onClick = onClick)
    }
}

@Composable
fun NoteView(note: Note, modifier: Modifier = Modifier, onAction: (NoteAction) -> Unit) {
    val button =
        when (note.action) {
            is NoteAction.Retry -> labels.tryAgain
            NoteAction.ShowAi -> labels.showHidden
            is NoteAction.LogIn -> labels.logIn
            NoteAction.FindNiches -> labels.findNiches
            null -> null
        }
    Notice(note.words, modifier, button) { note.action?.let(onAction) }
}

@Composable
fun PictureView(picture: Picture?, modifier: Modifier = Modifier) {
    AsyncImage(
        picture,
        null,
        modifier.background(MaterialTheme.colorScheme.surfaceContainer),
        contentScale = ContentScale.Crop,
    )
}

/** The picture of a video, with notches for its length and for whether someone watched it. */
@Composable
fun Thumbnail(video: VideoRow, modifier: Modifier = Modifier, isSmall: Boolean = false) {
    val ground = MaterialTheme.colorScheme.background
    Box(modifier.aspectRatio(16f / 9)) {
        PictureView(video.picture, Modifier.matchParentSize())
        video.length?.let {
            Text(
                it,
                Modifier.align(Alignment.BottomEnd)
                    .background(ground)
                    .padding(start = 8.dp, top = 3.dp, end = if (isSmall) 2.dp else EDGE / 2),
                style = MaterialTheme.typography.labelLarge,
            )
        }
        if (video.watched) {
            Icon(
                painterResource(R.drawable.check),
                labels.watched,
                Modifier.align(Alignment.TopEnd)
                    .background(ground)
                    .padding(start = 4.dp, bottom = 4.dp)
                    .size(if (isSmall) 18.dp else 24.dp),
                tint = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

/** A video in a list, as wide as its column. */
@Composable
fun VideoCard(video: VideoRow, previews: Previews, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val now by previews.now.collectAsStateWithLifecycle()
    val preview = now?.takeIf { it.video.site == video.site && it.video.id == video.id }
    DisposableEffect(video) { onDispose { previews.stop(video) } }
    val press =
        if (video.hasPreview)
            Modifier.combinedClickable(
                onLongClickLabel = labels.playPreview,
                onLongClick = { previews.toggle(video) },
                onClick = onClick,
            )
        else Modifier.clickable(onClick = onClick)
    Column(modifier.then(press).padding(bottom = 18.dp)) {
        Box {
            Thumbnail(video, Modifier.fillMaxWidth())
            preview?.let { PreviewPicture(it, Modifier.matchParentSize()) }
        }
        Text(
            video.title,
            Modifier.padding(start = EDGE, top = 8.dp, end = EDGE),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleMedium,
        )
        Muted(video.facts, Modifier.padding(horizontal = EDGE), maxLines = 1)
    }
}

@OptIn(UnstableApi::class)
@Composable
private fun PreviewPicture(preview: PlayingPreview, modifier: Modifier) {
    preview.player?.let { player ->
        val size by produceState(player.videoSize, player) {
            val listener =
                object : Player.Listener {
                    override fun onVideoSizeChanged(videoSize: VideoSize) {
                        value = videoSize
                    }
                }
            player.addListener(listener)
            awaitDispose { player.removeListener(listener) }
        }
        // Until then, the picture of the video stays.
        val shape = if (size.height == 0) null else size.width * size.pixelWidthHeightRatio / size.height
        Box(modifier.clipToBounds().then(if (shape == null) Modifier else Modifier.background(Color.Black))) {
            // A texture, because a list moves it, and cuts it off.
            PlayerSurface(
                player,
                Modifier.align(Alignment.Center).aspectRatio(shape ?: (16f / 9)).alpha(if (shape == null) 0f else 1f),
                SURFACE_TYPE_TEXTURE_VIEW,
            )
        }
    }
    preview.picture?.let { picture ->
        AndroidView(
            { ImageView(it).apply { scaleType = ImageView.ScaleType.CENTER_CROP } },
            modifier.clipToBounds(),
        ) {
            it.setImageDrawable(picture)
        }
    }
}

/** A video with its picture at the left. [more] is below the names. */
@Composable
fun VideoLine(
    video: VideoRow,
    modifier: Modifier = Modifier,
    more: @Composable () -> Unit = {},
    onClick: () -> Unit,
) {
    Row(
        modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = EDGE, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Thumbnail(video, Modifier.width(140.dp), isSmall = true)
        Column(Modifier.weight(1f)) {
            Text(
                video.title,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
            Muted(video.facts, maxLines = 1)
            more()
        }
    }
}

/** Text that is less important. */
@Composable
fun Muted(words: String, modifier: Modifier = Modifier, maxLines: Int = Int.MAX_VALUE) {
    Text(
        words,
        modifier,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** How far something is, from 0 to 1. */
@Composable
fun ProgressLine(part: Float, modifier: Modifier = Modifier, height: Dp = 4.dp) {
    val color = MaterialTheme.colorScheme.primary
    val rest = LocalContentColor.current.copy(alpha = 0.25f)
    Box(modifier.fillMaxWidth().heightIn(min = height).background(rest)) {
        Box(Modifier.fillMaxWidth(part.coerceIn(0f, 1f)).heightIn(min = height).background(color))
    }
}

/** A menu that comes from the bottom. */
@Composable
fun Sheet(onClose: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    // Half open, its end would be behind Android's buttons.
    val values = setOf(SheetValue.Hidden, SheetValue.Expanded)
    ModalBottomSheet(onClose, sheetState = rememberBottomSheetState(SheetValue.Hidden, values)) {
        // A quiet button usually has the color of the sheet, and would look like plain words.
        val colors = MaterialTheme.colorScheme
        MaterialTheme(colors.copy(secondaryContainer = colors.background)) {
            Column(
                Modifier.verticalScroll(rememberScrollState()).padding(bottom = 12.dp),
                content = content,
            )
        }
    }
}

/** One of several choices in a menu at the bottom. */
@Composable
fun ChoiceLine(words: String, isChosen: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).heightIn(min = 52.dp).padding(horizontal = 24.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val color = if (isChosen) MaterialTheme.colorScheme.primary else Color.Unspecified
        Text(
            words,
            Modifier.weight(1f),
            color = color,
            style =
                if (isChosen) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyLarge,
        )
        if (isChosen) {
            Icon(
                painterResource(R.drawable.check),
                null,
                Modifier.size(24.dp).semantics { contentDescription = labels.chosen },
                tint = MaterialTheme.colorScheme.primary,
            )
        }
    }
}
