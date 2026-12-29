package io.github.ladysharkyshark.curiosa

import android.app.ActivityManager
import android.app.Application
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import coil3.ImageLoader
import coil3.SingletonImageLoader
import io.github.ladysharkyshark.curiosa.core.Core
import io.github.ladysharkyshark.curiosa.core.Folders
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.logLine
import io.github.ladysharkyshark.curiosa.core.startLog
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Whether the core is there yet. */
sealed interface Start {
    data object Loading : Start

    data class Ready(val curiosa: Curiosa) : Start

    data class Failed(val words: String) : Start
}

/** Holds what lives as long as the process. */
class CuriosaApp : Application(), SingletonImageLoader.Factory {
    /** For work that should outlive the page that started it. */
    val scope: CoroutineScope = MainScope()

    private val _start = MutableStateFlow<Start>(Start.Loading)
    val start: StateFlow<Start> = _start

    /** The last link from another app, until it is open. */
    val arrived = MutableStateFlow<Arrival?>(null)

    override fun onCreate() {
        super.onCreate()
        startLog(noBackupFilesDir.resolve("log").path)
        logCrashes()
        val version = packageManager.getPackageInfo(packageName, 0).versionName
        logLine(Level.INFO, "Curiosa $version on ${Build.MODEL}, Android ${Build.VERSION.RELEASE}")
        logLastEnd()
        scope.launch {
            _start.value =
                try {
                    val core = withContext(Dispatchers.IO) { open() }
                    logLine(Level.INFO, "sites: ${core.describe()}")
                    Start.Ready(Curiosa(this@CuriosaApp, core))
                } catch (error: Exception) {
                    logLine(Level.ERROR, "it can't start: $error")
                    Start.Failed(error.message ?: error.toString())
                }
        }
    }

    private suspend fun open(): Core =
        Core.open(
            Folders(
                data = noBackupFilesDir.path,
                code = codeCacheDir.resolve("plugins").path,
                plugins = bundledPlugins().path,
            ),
            slowCodecs(),
        )

    /** The core reads files, and assets aren't. Android empties this folder at every update of the app. */
    private fun bundledPlugins(): File {
        val folder = codeCacheDir.resolve("bundled")
        if (!folder.exists()) {
            // It only gets its name once everything is in it.
            val unfinished = codeCacheDir.resolve("bundled-unfinished")
            unfinished.mkdirs()
            for (name in assets.list("plugins").orEmpty()) {
                assets.open("plugins/$name").use { from ->
                    unfinished.resolve(name).outputStream().use { from.copyTo(it) }
                }
            }
            unfinished.renameTo(folder)
        }
        return folder
    }

    /** Pictures come from the core, and only stay in memory. */
    override fun newImageLoader(context: Context): ImageLoader = pictureLoader(context, start)

    private fun logCrashes() {
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            logLine(Level.ERROR, "the app crashed in ${thread.name}: ${error.stackTraceToString()}")
            before?.uncaughtException(thread, error)
        }
    }

    /** Crashes of the core or of Android's libraries end the app before it can write anything. */
    private fun logLastEnd() {
        val manager = getSystemService(ActivityManager::class.java)
        val last = manager.getHistoricalProcessExitReasons(packageName, 0, 1).firstOrNull() ?: return
        val why =
            when (last.reason) {
                ApplicationExitInfo.REASON_ANR -> "it didn't react"
                ApplicationExitInfo.REASON_CRASH -> "it crashed"
                ApplicationExitInfo.REASON_CRASH_NATIVE -> "it crashed outside of Kotlin"
                ApplicationExitInfo.REASON_LOW_MEMORY -> "the memory was full"
                else -> return
            }
        logLine(Level.WARNING, "the last time, the app ended because $why (${last.description})")
    }
}

val Context.app: CuriosaApp
    get() = applicationContext as CuriosaApp
