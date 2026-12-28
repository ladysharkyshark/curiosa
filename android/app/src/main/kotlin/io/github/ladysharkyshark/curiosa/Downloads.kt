package io.github.ladysharkyshark.curiosa

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.net.Uri
import io.github.ladysharkyshark.curiosa.core.DownloadRow
import io.github.ladysharkyshark.curiosa.core.Downloads
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.Stage
import io.github.ladysharkyshark.curiosa.core.logLine
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** Android knows the job by this number. */
private const val JOB = 1

/**
 * The downloads. They run in the app while someone sees it. Outside of it, Android only lets them go on for as
 * long as a [DownloadJob] runs.
 */
class OpenDownloads(
    private val context: Context,
    curiosa: Curiosa,
    private val scope: CoroutineScope,
    private val isVisible: StateFlow<Boolean>,
) {
    private val signal = Signal()
    private val downloads: Downloads = curiosa.core.downloads(signal)
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _rows = MutableStateFlow<List<DownloadRow>?>(null)
    /** All of them, the newest first. `null` until they are read. */
    val rows: StateFlow<List<DownloadRow>?> = _rows

    /** Whether there is a job. */
    val hasJob = MutableStateFlow(false)

    init {
        scope.launch(thread) { signal.follow { _rows.value = downloads.read() } }
        scope.launch { curiosa.changes.collect { signal.changed() } }
        val isActive = rows.map { it.orEmpty().any(DownloadRow::isActive) }.distinctUntilChanged()
        scope.launch {
            combine(isActive, isVisible) { active, visible -> active && visible }
                .distinctUntilChanged()
                .collect { if (it) startJob() }
        }
        scope.launch {
            combine(isActive, isVisible, hasJob) { active, visible, job -> active && (visible || job) }
                .distinctUntilChanged()
                .collectLatest { if (it) curiosa.core.runDownloads() }
        }
    }

    /** Only possible while someone sees the app. */
    private fun startJob() {
        if (hasJob.value) return
        val job =
            JobInfo.Builder(JOB, ComponentName(context, DownloadJob::class.java))
                .setUserInitiated(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setEstimatedNetworkBytes(JobInfo.NETWORK_BYTES_UNKNOWN.toLong(), JobInfo.NETWORK_BYTES_UNKNOWN.toLong())
                .build()
        val result = context.getSystemService(JobScheduler::class.java).schedule(job)
        if (result != JobScheduler.RESULT_SUCCESS) {
            logLine(Level.WARNING, "Android has no job for the downloads, so they stop outside of the app")
        }
    }

    private fun act(action: Downloads.() -> Unit) {
        scope.launch(thread) {
            attempt { downloads.action() }
            signal.changed()
        }
    }

    fun pause(id: Long) = act { pause(id) }

    fun resume(id: Long) = act { resume(id) }

    fun pauseAll() = act { pauseAll() }

    fun resumeAll() = act { resumeAll() }

    fun remove(id: Long) = act { remove(id) }

    /** Copies the file to where someone chose. [onDone] gets whether that worked. */
    fun saveCopy(file: String, place: Uri, onDone: (Boolean) -> Unit) {
        scope.launch {
            val worked =
                kotlinx.coroutines.withContext(Dispatchers.IO) {
                    try {
                        val out = context.contentResolver.openOutputStream(place) ?: throw IOException()
                        out.use { to -> File(file).inputStream().use { it.copyTo(to) } }
                        true
                    } catch (error: IOException) {
                        logLine(Level.ERROR, "a download could not be copied: ${error.javaClass.simpleName}")
                        false
                    }
                }
            onDone(worked)
        }
    }
}

val DownloadRow.isActive
    get() = stage == Stage.ACTIVE || stage == Stage.FINISHING
