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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.Settings
import io.github.ladysharkyshark.curiosa.core.Share
import io.github.ladysharkyshark.curiosa.core.SiteSwitch
import io.github.ladysharkyshark.curiosa.core.logText
import io.github.ladysharkyshark.curiosa.shareFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private val HEIGHTS: List<UInt?> = listOf(null, 2160u, 1440u, 1080u, 720u, 480u)

private fun nameOf(height: UInt?) = if (height == null) "Automatic" else "Up to ${height}p"

private fun nameOf(share: Share) =
    when (share) {
        Share.LESS -> "Less"
        Share.NORMAL -> "Normal"
        Share.MORE -> "More"
    }

@Composable
fun SettingsPage(curiosa: Curiosa, below: PaddingValues, onOpen: (Page) -> Unit, onBack: () -> Unit) {
    var settings by remember { mutableStateOf(curiosa.core.settings()) }
    var choosesHeight by remember { mutableStateOf(false) }
    var choosesShare by remember { mutableStateOf<SiteSwitch?>(null) }
    val change = { new: Settings ->
        settings = new
        curiosa.changeSettings(new)
    }
    Column(Modifier.fillMaxSize()) {
        TopBar("Settings", onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(below)) {
            Heading("Videos")
            Line("Best quality", nameOf(settings.maxHeight)) { choosesHeight = true }
            SwitchLine(
                "Hide AI videos",
                "Videos that a site or you marked as made with AI stay out of all lists.",
                settings.hideAi,
            ) {
                change(settings.copy(hideAi = it))
            }
            SwitchLine(
                "Pause history",
                "What you watch is not added to it.",
                settings.historyPaused,
            ) {
                change(settings.copy(historyPaused = it))
            }
            Heading("Sites")
            for (site in settings.sites) {
                SwitchLine(site.name, null, site.on) { on ->
                    val sites = settings.sites.map { if (it.id == site.id) it.copy(on = on) else it }
                    change(settings.copy(sites = sites))
                }
            }
            Heading("Mixed lists")
            Muted(
                "How many videos of each site are in lists with others. Normal depends on its size.",
                Modifier.padding(horizontal = EDGE),
            )
            for (site in settings.sites.filter { it.on }) {
                Line(site.name, nameOf(site.share)) { choosesShare = site }
            }
            Heading("If something doesn't work")
            Line("Log", "What Curiosa did, without titles or addresses. You can share it.") {
                onOpen(Page.Log)
            }
        }
    }
    choosesShare?.let { site ->
        Sheet({ choosesShare = null }) {
            for (share in Share.entries) {
                ChoiceLine(nameOf(share), share == site.share) {
                    choosesShare = null
                    val sites =
                        settings.sites.map { if (it.id == site.id) it.copy(share = share) else it }
                    change(settings.copy(sites = sites))
                }
            }
        }
    }
    if (choosesHeight) {
        Sheet({ choosesHeight = false }) {
            for (height in HEIGHTS) {
                ChoiceLine(nameOf(height), height == settings.maxHeight) {
                    choosesHeight = false
                    change(settings.copy(maxHeight = height))
                }
            }
        }
    }
}

@Composable
private fun Heading(words: String) {
    Text(
        words,
        Modifier.padding(EDGE, 20.dp, EDGE, 6.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.primary,
        style = MaterialTheme.typography.titleMedium,
    )
}

@Composable
private fun Line(title: String, words: String, onClick: () -> Unit) {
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
private fun SwitchLine(title: String, words: String?, isOn: Boolean, onChange: (Boolean) -> Unit) {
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
        TopBar("Log", onBack) {
            IconAction(R.drawable.share, "Share the log") { context.shareFile("curiosa.log", log) }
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
