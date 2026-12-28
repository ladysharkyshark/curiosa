package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.core.OfferRow
import io.github.ladysharkyshark.curiosa.core.PluginPlace
import io.github.ladysharkyshark.curiosa.core.PluginRow
import io.github.ladysharkyshark.curiosa.core.PluginsView
import io.github.ladysharkyshark.curiosa.core.RepoRow
import io.github.ladysharkyshark.curiosa.labels

/** Sites that can be added, and the repos that they come from. */
@Composable
fun PluginsPage(curiosa: Curiosa, below: PaddingValues, onBack: () -> Unit) {
    val plugins = curiosa.plugins
    val view by plugins.view.collectAsStateWithLifecycle()
    val now = view ?: return
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.addSite, onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(below).imePadding()) {
            for (offer in now.offers) {
                Offer(now, offer) { plugins.look(offer.repo, offer.id) }
            }
            if (now.offers.isEmpty()) {
                Muted(if (now.repos.isEmpty()) labels.noRepos else labels.noOtherSites, Modifier.padding(EDGE, 8.dp))
            }
            Told(now, PluginPlace.Offers)

            Row(Modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.Bottom) {
                Box(Modifier.weight(1f)) { Heading(labels.pluginsFrom) }
                when {
                    now.repos.isEmpty() -> {}
                    now.checking -> Muted(labels.checking, Modifier.padding(EDGE, 10.dp))
                    else -> LinkButton(labels.checkNow, onClick = plugins::check)
                }
            }
            for (repo in now.repos) Repo(now, repo) { plugins.removeRepo(repo.address) }

            // Empty again once it was added.
            val address = remember(now.removed, now.repos.size) { TextFieldState(now.removed) }
            Column(Modifier.padding(horizontal = EDGE)) {
                val canAdd = now.busy == null && address.text.isNotBlank()
                Entry(address, labels.repoAddress, labels.repoAddress, KeyboardType.Uri, labels.add, canAdd) {
                    plugins.addRepo(address.text.toString())
                }
            }
            if (!Told(now, PluginPlace.Add)) Muted(labels.repoWarning, Modifier.padding(EDGE, 8.dp))
        }
    }
    now.question?.let { question ->
        val words = question.words
        Question(words.joinToString("\n\n"), labels.install, plugins::cancel, plugins::install)
    }
}

/** What happens at a place, or what came of it. Says whether there is something. */
@Composable
fun Told(view: PluginsView, place: PluginPlace): Boolean {
    val told = listOfNotNull(view.busy, view.told).find { it.place == place } ?: return false
    if (told.failed) Warning(told.words)
    else Text(told.words, Modifier.padding(EDGE, 4.dp), style = MaterialTheme.typography.bodyLarge)
    return true
}

@Composable
private fun Offer(view: PluginsView, offer: OfferRow, onInstall: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = EDGE, top = 8.dp, end = EDGE, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(offer.name, style = MaterialTheme.typography.titleMedium)
            Muted(offer.about)
        }
        if (offer.canInstall && view.busy == null) BigButton(labels.install, onClick = onInstall)
    }
    Told(view, PluginPlace.Offer(offer.repo, offer.id))
}

@Composable
private fun Repo(view: PluginsView, repo: RepoRow, onRemove: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = EDGE, top = 4.dp, end = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(repo.name, style = MaterialTheme.typography.bodyLarge)
            Muted(repo.about)
        }
        if (view.busy == null) LinkButton(labels.remove, onClick = onRemove)
    }
    repo.problem?.let { Warning(it) }
}

/** The plugin of a site, on the page of that site. */
@Composable
fun PluginPart(curiosa: Curiosa, view: PluginsView, plugin: PluginRow, onBack: () -> Unit) {
    val plugins = curiosa.plugins
    val isFree = view.busy == null
    var isAsking by rememberSaveable { mutableStateOf(false) }
    Heading(labels.plugin)
    Column(Modifier.padding(horizontal = EDGE, vertical = 8.dp)) {
        Text("${labels.version} ${plugin.version}", style = MaterialTheme.typography.bodyLarge)
        SelectionContainer { Muted(listOfNotNull(plugin.from, plugin.connects).joinToString("\n")) }
    }
    plugin.update?.let { update ->
        Text(update.words, Modifier.padding(EDGE, 4.dp), style = MaterialTheme.typography.bodyLarge)
        if (isFree) {
            BigButton(labels.update, Modifier.padding(EDGE, 4.dp)) { plugins.update(plugin.id, update.version) }
        }
    }
    plugin.problem?.let { Warning("${labels.noUpdate} $it") }
    Told(view, PluginPlace.Site(plugin.id))
    Row(Modifier.padding(horizontal = 4.dp)) {
        plugin.goBack?.let { words -> if (isFree) LinkButton(words) { plugins.goBack(plugin.id) } }
        if (plugin.remove != null && isFree) LinkButton(labels.remove) { isAsking = true }
    }
    if (isAsking) {
        Question(plugin.remove.orEmpty(), labels.remove, { isAsking = false }) {
            plugins.remove(plugin.id)
            onBack()
        }
    }
}
