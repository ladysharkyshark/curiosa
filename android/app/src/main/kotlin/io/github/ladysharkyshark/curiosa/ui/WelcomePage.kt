package io.github.ladysharkyshark.curiosa.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.labels

/** What a new app shows first: that it is for adults, and which sites it will show. */
@Composable
fun WelcomePage(curiosa: Curiosa) {
    val activity = LocalActivity.current
    val sites = remember { curiosa.core.welcomeSites() }
    var settings by remember { mutableStateOf(curiosa.core.settings()) }
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(EDGE),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // The buttons below are always visible, also with large text.
        Column(
            Modifier.weight(1f).widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()),
            Arrangement.spacedBy(8.dp),
        ) {
            Text(
                "Curiosa",
                Modifier.padding(top = 24.dp, bottom = 8.dp),
                color = MaterialTheme.colorScheme.primary,
                fontFamily = nameFont,
                fontSize = 56.sp,
            )
            Text(
                labels.welcomeAdults,
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineSmall,
            )
            Muted(labels.welcomeAdultsDetails)
            Text(
                labels.sites,
                Modifier.padding(top = 16.dp).semantics { heading() },
                style = MaterialTheme.typography.titleMedium,
            )
            for (site in sites) {
                val isOn = settings.sites.any { it.id == site.id && it.on }
                Column(Modifier.background(MaterialTheme.colorScheme.surfaceContainer)) {
                    SwitchLine(site.name, site.has, isOn) { on ->
                        val changed = settings.sites.map { if (it.id == site.id) it.copy(on = on) else it }
                        settings = settings.copy(sites = changed)
                        curiosa.changeSettings(settings)
                    }
                }
            }
            Muted(labels.welcomeLater, Modifier.padding(bottom = 16.dp))
        }
        BigButton(labels.welcomeGoOn, Modifier.widthIn(max = 560.dp).fillMaxWidth()) { curiosa.welcomed() }
        TextButton({ activity?.finish() }, shape = MaterialTheme.shapes.small) {
            Text(labels.welcomeLeave, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
