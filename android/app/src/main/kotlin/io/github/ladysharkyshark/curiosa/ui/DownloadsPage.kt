package io.github.ladysharkyshark.curiosa.ui

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.core.DownloadRow
import io.github.ladysharkyshark.curiosa.core.Stage
import io.github.ladysharkyshark.curiosa.labels
import java.io.File

/** What is downloaded, and what waits for that. */
@Composable
fun DownloadsPage(curiosa: Curiosa, below: PaddingValues, onBack: () -> Unit) {
    val downloads = curiosa.downloads
    val context = LocalContext.current
    val rows by downloads.rows.collectAsStateWithLifecycle()
    var asksFor by rememberSaveable { mutableStateOf<Long?>(null) }
    var copied by rememberSaveable { mutableStateOf<String?>(null) }
    val save =
        rememberLauncherForActivityResult(CreateDocument("video/mp4")) { place ->
            val file = copied
            if (place != null && file != null) {
                downloads.saveCopy(file, place) { worked ->
                    val words = if (worked) labels.saveCopyDone else labels.saveCopyFailed
                    Toast.makeText(context, words, Toast.LENGTH_LONG).show()
                }
            }
        }
    val now = rows ?: return
    Column(Modifier.fillMaxSize()) {
        TopBar(labels.downloads, onBack) {
            if (now.any { it.stage == Stage.ACTIVE }) LinkButton(labels.pauseAll, onClick = downloads::pauseAll)
            else if (now.any { it.stage == Stage.PAUSED }) {
                LinkButton(labels.resumeAll, onClick = downloads::resumeAll)
            }
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = below) {
            val part = { title: String, part: List<DownloadRow> ->
                part(title, part, curiosa, { asksFor = it.id }) {
                    copied = it.file
                    save.launch(File(it.file.orEmpty()).name)
                }
            }
            part(labels.downloadsQueue, now.filter { it.stage != Stage.DONE })
            part(labels.downloadsFinished, now.filter { it.stage == Stage.DONE })
            item("words") {
                Muted(if (now.isEmpty()) labels.downloadsEmpty else labels.downloadsOnPhone, Modifier.padding(EDGE))
            }
        }
    }
    asksFor?.let { id ->
        Question(labels.deleteDownloadQuestion, labels.deleteFile, { asksFor = null }) { downloads.remove(id) }
    }
}

private fun LazyListScope.part(
    title: String,
    rows: List<DownloadRow>,
    curiosa: Curiosa,
    onAsk: (DownloadRow) -> Unit,
    onSave: (DownloadRow) -> Unit,
) {
    if (rows.isEmpty()) return
    item(title) { Heading(title) }
    items(rows, { it.id }) { row -> Download(curiosa, row, Modifier.animateItem(), { onAsk(row) }) { onSave(row) } }
}

@Composable
private fun Download(
    curiosa: Curiosa,
    row: DownloadRow,
    modifier: Modifier,
    onAsk: () -> Unit,
    onSave: () -> Unit,
) {
    val downloads = curiosa.downloads
    Column(modifier) {
        val state = @Composable {
            Text(
                row.state,
                color =
                    if (row.stage == Stage.FAILED) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
            row.progress?.let { ProgressLine(it, Modifier.padding(top = 4.dp)) }
            Unit
        }
        VideoLine(row.video, more = state) { curiosa.player.open(row.video.site, row.video.id) }
        Row(Modifier.padding(start = 4.dp)) {
            val cancel = @Composable { LinkButton(labels.cancel) { downloads.remove(row.id) } }
            when (row.stage) {
                Stage.ACTIVE -> LinkButton(labels.pause) { downloads.pause(row.id) }
                Stage.PAUSED -> LinkButton(labels.resume) { downloads.resume(row.id) }
                Stage.FAILED -> LinkButton(labels.tryAgain) { downloads.resume(row.id) }
                Stage.FINISHING -> {}
                Stage.DONE -> LinkButton(labels.saveCopy, onClick = onSave)
            }
            if (row.stage == Stage.DONE) LinkButton(labels.deleteAsk, onClick = onAsk) else cancel()
        }
    }
}
