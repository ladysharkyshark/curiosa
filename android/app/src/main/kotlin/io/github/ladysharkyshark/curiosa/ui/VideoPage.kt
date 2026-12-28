package io.github.ladysharkyshark.curiosa.ui

import android.Manifest
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.OpenVideo
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.CommentRow
import io.github.ladysharkyshark.curiosa.core.CommentsView
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.Person
import io.github.ladysharkyshark.curiosa.core.PlaylistChoice
import io.github.ladysharkyshark.curiosa.core.WatchView
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page
import io.github.ladysharkyshark.curiosa.share
import kotlinx.coroutines.launch

/** What is below a large video. */
@Composable
fun VideoPage(curiosa: Curiosa, video: OpenVideo, page: WatchView, onOpen: (Page) -> Unit) {
    // Another video starts at the top again.
    key(video) {
        val comments by video.comments.collectAsStateWithLifecycle()
        var tab by rememberSaveable { mutableIntStateOf(0) }
        LazyColumn(
            Modifier.fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                // Android's buttons would lie on the text.
                .navigationBarsPadding(),
            rememberLazyListState(),
        ) {
            // Without a title there is nothing to say yet, or the video says what the problem is.
            if (page.title.isNotEmpty()) item("about") { About(curiosa, video, page, onOpen) }
            // The site answers with the address and all the rest at once.
            if (page.url == null) return@LazyColumn
            item("tabs") {
                SecondaryTabRow(
                    tab,
                    Modifier.padding(top = 8.dp, bottom = 12.dp),
                    containerColor = MaterialTheme.colorScheme.background,
                ) {
                    listOf(labels.related, labels.comments).forEachIndexed { place, words ->
                        Tab(
                            selected = tab == place,
                            onClick = {
                                tab = place
                                // They are only loaded for someone who wants to read them.
                                if (place == 1 && comments.threads.isEmpty() && comments.more != null) {
                                    video.moreComments()
                                }
                            },
                            text = { Text(words, style = MaterialTheme.typography.titleMedium) },
                        )
                    }
                }
            }
            if (tab == 0) related(curiosa, page) else comments(video, comments)
            item("end") { Box(Modifier.padding(bottom = 16.dp)) }
        }
    }
}

private fun LazyListScope.related(curiosa: Curiosa, page: WatchView) {
    page.hiddenRelated?.let { item("hidden") { Muted(it, Modifier.padding(EDGE, 0.dp, EDGE, 8.dp)) } }
    items(page.related, { "related ${it.id}" }) { other ->
        VideoLine(other) { curiosa.player.open(other.site, other.id) }
    }
}

private fun LazyListScope.comments(video: OpenVideo, comments: CommentsView) {
    items(comments.threads, { "comment ${it.id}" }) { thread ->
        Column(Modifier.padding(bottom = 14.dp)) {
            CommentText(thread.comment, Modifier.padding(horizontal = EDGE))
            thread.toggle?.let {
                LinkButton(it, Modifier.padding(start = 4.dp)) { video.toggleReplies(thread.id) }
            }
            for (reply in thread.replies) {
                CommentText(reply, Modifier.padding(start = EDGE * 2, end = EDGE, bottom = 8.dp))
            }
        }
    }
    item("comments end") {
        Column(Modifier.padding(horizontal = 4.dp)) {
            if (comments.end.isNotEmpty()) Muted(comments.end, Modifier.padding(horizontal = 12.dp))
            comments.more?.let { LinkButton(it, onClick = video::moreComments) }
        }
    }
}

@Composable
private fun CommentText(comment: CommentRow, modifier: Modifier) {
    Column(modifier) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                comment.author,
                Modifier.weight(1f, fill = false),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
            Muted(comment.facts, maxLines = 1)
        }
        Text(comment.text, style = MaterialTheme.typography.bodyLarge)
    }
}

/** The title, the people and what someone can do with the video. */
@Composable
private fun About(curiosa: Curiosa, video: OpenVideo, page: WatchView, onOpen: (Page) -> Unit) {
    var isOpen by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(top = 12.dp)) {
        Text(
            page.title,
            Modifier.padding(horizontal = EDGE).semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        Muted(page.facts, Modifier.padding(EDGE, 2.dp, EDGE, 10.dp))
        page.creator?.let { creator ->
            Row(
                Modifier.fillMaxWidth().padding(horizontal = EDGE),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Text(
                    creator.name,
                    Modifier.weight(1f).clickable { onOpen(creator.page()) }.padding(vertical = 12.dp),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleMedium,
                )
                if (page.canSubscribe) SubscribeButton(page.subscribed, onChange = video::subscribe)
            }
        }
        Actions(curiosa, video, page)
        page.told?.let {
            Text(
                it,
                Modifier.padding(horizontal = EDGE, vertical = 4.dp),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        if (page.people.isNotEmpty()) {
            Chips(page.people, Person::name, { true }) { onOpen(it.page()) }
        }
        if (page.niches.isNotEmpty()) {
            Chips(page.niches, NicheRow::name, { it.followed }) { onOpen(it.page()) }
        }
        Row(Modifier.padding(horizontal = 4.dp)) {
            LinkButton(if (page.ai) labels.notAi else labels.markAi) { video.mark(!page.ai) }
            if (page.creator != null) {
                LinkButton(if (page.creatorAi) labels.uploaderNotAi else labels.markUploaderAi) {
                    video.markCreator(!page.creatorAi)
                }
            }
        }
        val description = page.description.orEmpty().trim()
        if (description.isNotEmpty()) {
            Text(
                description,
                Modifier.clickable(onClickLabel = if (isOpen) labels.showLess else labels.showAll) {
                        isOpen = !isOpen
                    }
                    .fillMaxWidth()
                    .padding(horizontal = EDGE, vertical = 6.dp),
                maxLines = if (isOpen) Int.MAX_VALUE else 3,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        val tags = if (isOpen) page.tags else page.tags.take(FEW_TAGS)
        if (tags.isNotEmpty()) {
            Chips(tags, { it }) { onOpen(Page.Search(it)) }
            if (page.tags.size > FEW_TAGS) {
                LinkButton(if (isOpen) labels.showLess else labels.showAll, Modifier.padding(start = 4.dp)) {
                    isOpen = !isOpen
                }
            }
        }
    }
}

private const val FEW_TAGS = 8

/** Something that someone can do with a video. */
class VideoAction(
    @param:DrawableRes val icon: Int,
    val words: String,
    val isOn: Boolean = false,
    val works: Boolean = true,
    val onClick: () -> Unit,
)

/** What someone can keep of the video, or tell others. */
@Composable
private fun Actions(curiosa: Curiosa, video: OpenVideo, page: WatchView) {
    val actions = videoActions(curiosa, video, page, labels.addToPlaylist)
    FlowRow(Modifier.padding(horizontal = 4.dp)) {
        for (action in actions) {
            IconWords(
                action.icon,
                action.words,
                isOn = action.isOn,
                works = action.works,
                onClick = action.onClick,
            )
        }
    }
}

/** The buttons for that. It also shows the questions that they lead to. */
@Composable
fun videoActions(
    curiosa: Curiosa,
    video: OpenVideo,
    page: WatchView,
    playlistWords: String,
): List<VideoAction> {
    val context = LocalContext.current
    var choosesPlaylist by rememberSaveable(video.id) { mutableStateOf(false) }
    val downloads by curiosa.downloads.rows.collectAsStateWithLifecycle()
    val download = downloads?.find { it.video.site == video.site && it.video.id == video.id }?.button
    // Whatever the answer is. A download that starts before it would have no notification.
    val askAndDownload = rememberLauncherForActivityResult(RequestPermission()) { video.download() }
    if (choosesPlaylist) PlaylistChoices(video) { choosesPlaylist = false }
    return buildList {
        if (page.canKeep) add(VideoAction(R.drawable.add, playlistWords) { choosesPlaylist = true })
        if (page.canKeep || download != null) {
            val words = download?.words ?: labels.download
            add(
                VideoAction(R.drawable.downloads, words, works = download?.works != false) {
                    askAndDownload.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            )
        }
        page.liked?.let { liked ->
            val icon = if (liked) R.drawable.liked else R.drawable.like
            val words = if (liked) labels.liked else labels.like
            add(VideoAction(icon, words, isOn = liked) { video.like(!liked) })
        }
        page.url?.let { url ->
            add(VideoAction(R.drawable.share, labels.share) { context.share(url) })
        }
    }
}

/** Which playlists have the video. */
@Composable
private fun PlaylistChoices(video: OpenVideo, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    var choices by remember { mutableStateOf<List<PlaylistChoice>?>(null) }
    var isNaming by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) { choices = video.playlists() }
    // It would open too low, and grow.
    val now = choices ?: return
    val change = { action: suspend () -> Unit ->
        scope.launch {
            action()
            choices = video.playlists()
        }
        Unit
    }
    Sheet(onClose) {
        for (choice in now) {
            ChoiceLine(choice.name, choice.has) { change { video.put(choice.id, !choice.has) } }
        }
        ChoiceLine(labels.newPlaylist, isChosen = false) { isNaming = true }
    }
    if (isNaming) {
        NameDialog("", labels.create, { isNaming = false }) { change { video.putInNew(it) } }
    }
}

@Composable
private fun <T> Chips(things: List<T>, name: (T) -> String, isPink: (T) -> Boolean = { false }, onClick: (T) -> Unit) {
    FlowRow(
        Modifier.padding(horizontal = EDGE, vertical = 4.dp),
        Arrangement.spacedBy(8.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        for (thing in things) {
            Text(
                name(thing),
                Modifier.background(MaterialTheme.colorScheme.surfaceContainer)
                    .clickable { onClick(thing) }
                    .padding(horizontal = 12.dp, vertical = 9.dp),
                color =
                    if (isPink(thing)) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                style = MaterialTheme.typography.titleSmall,
            )
        }
    }
}
