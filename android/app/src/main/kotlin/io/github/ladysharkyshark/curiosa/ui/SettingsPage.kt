package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.chooseLinks
import io.github.ladysharkyshark.curiosa.core.PluginPlace
import io.github.ladysharkyshark.curiosa.core.Settings
import io.github.ladysharkyshark.curiosa.core.logText
import io.github.ladysharkyshark.curiosa.core.qualityName
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.shareFile
import io.github.ladysharkyshark.curiosa.version
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private val HEIGHTS: List<UInt?> = listOf(null, 2160u, 1440u, 1080u, 720u, 480u)

private enum class Choice {
    Quality,
    DownloadQuality,
    AtOnce,
}

@Composable
fun SettingsPage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit, onBack: () -> Unit) {
    var settings by remember { mutableStateOf(curiosa.core.settings()) }
    val context = LocalContext.current
    var chooses by rememberSaveable { mutableStateOf<Choice?>(null) }
    val change = { new: Settings ->
        settings = new
        curiosa.changeSettings(new)
    }
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.settings, onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(below)) {
            IncognitoBanner(curiosa, details = labels.incognitoChanges)
            Heading(labels.sites)
            val plugins by curiosa.plugins.view.collectAsStateWithLifecycle()
            plugins?.let { now ->
                for (site in now.sites) {
                    val words = listOfNotNull(site.about, site.update?.words, site.problem)
                    Line(site.name, words.joinToString("\n")) { onOpen(Page.Site(site.id)) }
                }
                for (problem in now.failed) Warning(problem)
                Told(now, PluginPlace.Offers)
            }
            Line(labels.addSite, labels.pluginsFrom) { onOpen(Page.Plugins) }
            Line(labels.openLinks, labels.openLinksDetails) { context.chooseLinks() }
            Heading(labels.playback)
            Line(labels.settingQuality, qualityName(settings.maxHeight)) { chooses = Choice.Quality }
            SwitchLine(
                labels.settingHideAi,
                labels.settingHideAiDetails,
                settings.hideAi,
            ) {
                change(settings.copy(hideAi = it))
            }
            SwitchLine(labels.settingPreviews, labels.previewsOnPhone, settings.previews) {
                change(settings.copy(previews = it))
            }
            Heading(labels.downloads)
            Line(labels.settingDownloadQuality, qualityName(settings.downloadHeight)) {
                chooses = Choice.DownloadQuality
            }
            Line(labels.settingAtOnce, "${settings.downloadsAtOnce}") { chooses = Choice.AtOnce }
            PrivacyPart(curiosa, settings, change)
            BackupPart(curiosa)
            Heading(labels.somethingWrong)
            Line(labels.log, labels.logDetails) {
                onOpen(Page.Log)
            }
            Heading(labels.about)
            // For people who report a problem.
            Muted("Curiosa ${context.version()}", Modifier.padding(EDGE, 8.dp))
            Line(labels.licenses, labels.licensesDetails) { onOpen(Page.Licenses) }
        }
    }
    val choice = @Composable { words: String, isChosen: Boolean, new: Settings ->
        ChoiceLine(words, isChosen) {
            chooses = null
            change(new)
        }
    }
    chooses?.let {
        Sheet({ chooses = null }) {
            when (it) {
                Choice.Quality ->
                    for (height in HEIGHTS) {
                        choice(qualityName(height), height == settings.maxHeight, settings.copy(maxHeight = height))
                    }
                Choice.DownloadQuality ->
                    for (height in HEIGHTS) {
                        choice(
                            qualityName(height),
                            height == settings.downloadHeight,
                            settings.copy(downloadHeight = height),
                        )
                    }
                Choice.AtOnce ->
                    for (count in 1u..4u) {
                        choice("$count", count == settings.downloadsAtOnce, settings.copy(downloadsAtOnce = count))
                    }
            }
        }
    }
}

@Composable
fun Heading(words: String) {
    Text(
        words,
        Modifier.padding(EDGE, 20.dp, EDGE, 6.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.primary,
        style = MaterialTheme.typography.titleMedium,
    )
}

@Composable
fun Line(title: String, words: String, onClick: () -> Unit) {
    Column(
        Modifier.fillMaxWidth()
            .clickable(onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = EDGE, vertical = 8.dp)
    ) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        Muted(words)
    }
}

@Composable
fun SwitchLine(title: String, words: String?, isOn: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth()
            .toggleable(isOn, role = Role.Switch, onValueChange = onChange)
            .heightIn(min = 56.dp)
            .padding(horizontal = EDGE, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 16.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            words?.let { Muted(it) }
        }
        Switch(isOn, onCheckedChange = null)
    }
}

/** The log as it was when the page opened. */
@Composable
fun LogPage(below: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val log by produceState("") { value = withContext(Dispatchers.IO) { logText() } }
    val lines = remember(log) { log.lines() }
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.log, onBack) {
            IconAction(R.drawable.share, labels.logShare) { context.shareFile("curiosa.log", log) }
        }
        val state = rememberLazyListState()
        LaunchedEffect(lines) { state.scrollToItem(lines.lastIndex) }
        SelectionContainer {
            LazyColumn(
                Modifier.fillMaxSize().padding(horizontal = EDGE),
                state,
                contentPadding = below,
            ) {
                items(lines) {
                    Text(
                        it,
                        Modifier.padding(bottom = 4.dp),
                        fontFamily = FontFamily.Monospace,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}
