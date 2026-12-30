package io.github.ladysharkyshark.curiosa.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.browse
import io.github.ladysharkyshark.curiosa.core.links
import io.github.ladysharkyshark.curiosa.core.versionWords
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.version

/** The version, for people who report a problem, and where Curiosa comes from. */
@Composable
fun AboutPage(below: PaddingValues, onOpen: (Page) -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val links = remember { links() }
    val version = remember { versionWords(context.version()) }
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.about, onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(below)) {
            Text(version, Modifier.padding(EDGE, 8.dp), style = MaterialTheme.typography.titleMedium)
            Muted(labels.noStatistics, Modifier.padding(EDGE, 0.dp, EDGE, 8.dp))
            Line(labels.news, labels.newsDetails) { context.browse(links.news) }
            Line(labels.sourceCode, labels.sourceCodeDetails) { context.browse(links.source) }
            Line(labels.reportProblem, labels.reportProblemDetails) { context.browse(links.problem) }
            Line(labels.reportSecurity, labels.reportSecurityDetails) { context.browse(links.security) }
            Line(labels.licenses, labels.licensesDetails) { onOpen(Page.Licenses) }
        }
    }
}
