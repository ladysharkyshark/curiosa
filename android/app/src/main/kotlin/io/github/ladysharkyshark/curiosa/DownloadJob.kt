package io.github.ladysharkyshark.curiosa

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobParameters
import android.app.job.JobService
import android.content.Intent
import io.github.ladysharkyshark.curiosa.core.DownloadRow
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.downloadsRunning
import io.github.ladysharkyshark.curiosa.core.logLine
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.takeWhile
import kotlinx.coroutines.launch

private const val CHANNEL = "downloads"
private const val NOTIFICATION = 1

/** Keeps the app alive outside of it for as long as something is downloaded. The core does the work. */
class DownloadJob : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        logLine(Level.INFO, "Android starts the job for the downloads")
        val channel = NotificationChannel(CHANNEL, labels.downloads, NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        show(params, emptyList())
        work =
            app.scope.launch {
                val downloads = app.start.filterIsInstance<Start.Ready>().first().curiosa.downloads
                downloads.hasJob.value = true
                downloads.rows
                    .filterNotNull()
                    .map { it.filter(DownloadRow::isActive) }
                    .takeWhile { it.isNotEmpty() }
                    .conflate()
                    .collect {
                        show(params, it)
                        delay(1000)
                    }
                logLine(Level.INFO, "all downloads are done or paused")
                downloads.hasJob.value = false
                jobFinished(params, false)
            }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        logLine(Level.INFO, "Android stops the job for the downloads, reason ${params.stopReason}")
        work?.cancel()
        val downloads = (app.start.value as? Start.Ready)?.curiosa?.downloads
        downloads?.hasJob?.value = false
        val isWanted = params.stopReason != JobParameters.STOP_REASON_USER
        if (!isWanted) downloads?.pauseAll()
        // Then it starts again when there is a connection.
        return isWanted
    }

    /** Other people can see it, so it only has the number. */
    private fun show(params: JobParameters, active: List<DownloadRow>) {
        val open = Intent(this, MainActivity::class.java)
        val parts = active.mapNotNull { it.progress }
        val part = if (parts.isEmpty()) 0 else (parts.average() * 100).toInt()
        val notification =
            Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.downloads)
                .setContentTitle(downloadsRunning(active.size.toUInt()))
                .setProgress(100, part, parts.isEmpty())
                .setContentIntent(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .build()
        setNotification(params, NOTIFICATION, notification, JOB_END_NOTIFICATION_POLICY_REMOVE)
    }
}
