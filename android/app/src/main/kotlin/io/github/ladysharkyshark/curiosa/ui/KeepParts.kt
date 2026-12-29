package io.github.ladysharkyshark.curiosa.ui

import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.ask
import io.github.ladysharkyshark.curiosa.core.Settings
import io.github.ladysharkyshark.curiosa.deleteEverything
import io.github.ladysharkyshark.curiosa.exportTo
import io.github.ladysharkyshark.curiosa.hasScreenLock
import io.github.ladysharkyshark.curiosa.importFrom
import io.github.ladysharkyshark.curiosa.labels
import java.time.LocalDate

/** Says what incognito means, or nothing. */
@Composable
fun IncognitoBanner(curiosa: Curiosa, modifier: Modifier = Modifier, details: String = labels.incognitoDetails) {
    val isIncognito by curiosa.isIncognito.collectAsStateWithLifecycle()
    if (!isIncognito) return
    Row(
        modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainer).padding(start = EDGE),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(vertical = 10.dp)) {
            Text(labels.incognito, style = MaterialTheme.typography.titleMedium)
            Muted(details)
        }
        LinkButton(labels.incognitoLeave) { curiosa.setIncognito(false) }
    }
}

/** What the app remembers, and who can see it. */
@Composable
fun PrivacyPart(curiosa: Curiosa, settings: Settings, onChange: (Settings) -> Unit) {
    val isIncognito by curiosa.isIncognito.collectAsStateWithLifecycle()
    val activity = LocalActivity.current
    var problem by remember { mutableStateOf<String?>(null) }
    Heading(labels.privacy)
    // What is changed while incognito would be gone afterwards, and with it the lock.
    if (!isIncognito && activity != null) {
        SwitchLine(labels.settingLock, labels.lockOnPhone, settings.lock) { on ->
            problem = null
            if (hasScreenLock(activity)) ask(activity) { onChange(settings.copy(lock = on)) }
            else if (on) problem = labels.lockNeedsScreenLock
            else onChange(settings.copy(lock = false))
        }
        problem?.let {
            // The switch can be at the very bottom, and then this would be out of sight.
            val place = remember { BringIntoViewRequester() }
            LaunchedEffect(it) {
                // It has no place before it was drawn.
                withFrameNanos {}
                place.bringIntoView()
            }
            Box(Modifier.bringIntoViewRequester(place)) { Warning(it) }
        }
    }
    SwitchLine(labels.settingRemember, labels.settingRememberDetails, !settings.historyPaused) {
        onChange(settings.copy(historyPaused = !it))
    }
    SwitchLine(labels.goIncognito, labels.incognitoDetails, isIncognito, curiosa::setIncognito)
    SwitchLine(labels.settingStartIncognito, labels.settingStartIncognitoDetails, settings.startIncognito) {
        onChange(settings.copy(startIncognito = it))
    }
}

/** Export, import, and deleting everything. */
@Composable
fun BackupPart(curiosa: Curiosa) {
    val context = LocalContext.current
    var told by remember { mutableStateOf<Pair<String, Boolean>?>(null) }
    var isAsking by rememberSaveable { mutableStateOf(false) }
    val tell = { words: String, worked: Boolean -> told = words to worked }
    val export =
        rememberLauncherForActivityResult(CreateDocument("application/json")) { place ->
            place?.let { curiosa.exportTo(context, it, tell) }
        }
    val import =
        rememberLauncherForActivityResult(OpenDocument()) { place ->
            place?.let { curiosa.importFrom(context, it, tell) }
        }
    Heading(labels.backup)
    Line(labels.export, labels.exportDetails) {
        // Without a name that says what it is, because others can see the folder.
        export.launch("curiosa-${LocalDate.now()}.json")
    }
    // Not every app that has files knows this type.
    Line(labels.import, labels.importDetails) { import.launch(arrayOf("*/*")) }
    Line(labels.settingDelete, labels.settingDeleteDetails) { isAsking = true }
    told?.let { (words, worked) ->
        if (worked) Text(words, Modifier.padding(EDGE, 4.dp), style = MaterialTheme.typography.bodyLarge)
        else Warning(words)
    }
    Muted(labels.noStatistics, Modifier.padding(EDGE, 8.dp))
    if (isAsking) {
        Question(labels.deleteEverythingQuestion, labels.deleteEverything, { isAsking = false }) {
            curiosa.deleteEverything(tell)
        }
    }
}
