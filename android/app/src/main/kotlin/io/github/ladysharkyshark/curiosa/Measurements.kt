package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.os.Build
import android.os.Debug
import android.webkit.WebView
import androidx.media3.common.Player
import io.github.ladysharkyshark.curiosa.core.InternalException
import io.github.ladysharkyshark.curiosa.core.Measured
import io.github.ladysharkyshark.curiosa.core.PluginFiles
import io.github.ladysharkyshark.curiosa.core.Way
import io.github.ladysharkyshark.curiosa.core.measureErrors
import io.github.ladysharkyshark.curiosa.core.measurePlugins
import io.github.ladysharkyshark.curiosa.core.panicOnPurpose
import java.io.File
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the page shows. */
data class Progress(
    /** What it does now, or null if it is not running. */
    val step: String? = null,
    val report: String = "",
    val finished: Boolean = false,
    /** The last run ended in the middle of a step, so the app crashed there. */
    val interrupted: Boolean = false,
)

/**
 * Finds out how plugins, videos and logins work on this phone. It contacts no site.
 *
 * A step can crash the app. So the results are kept in files, and the next start goes on after that step.
 */
class Measurements(private val app: CuriosaApp) {
    private val reportFile = File(app.filesDir, "report.txt")
    /** The number of the step that is running. */
    private val stepFile = File(app.filesDir, "step.txt")

    private val mutableProgress = MutableStateFlow(readLast())
    val progress: StateFlow<Progress> = mutableProgress.asStateFlow()

    /** The player of the video that is measured now, for the page to show. */
    val player = MutableStateFlow<Player?>(null)

    private class Step(val name: String, val run: suspend () -> List<String>)

    private val steps =
        listOf(
            Step("The phone") { describePhone() },
            Step("Errors in the core") { listOf(panic()) },
            pluginStep("Plugins, compiled", Way.COMPILED),
            Step("Broken plugins, compiled") { errors(Way.COMPILED) },
            pluginStep("Plugins, without signals", Way.WITHOUT_SIGNALS),
            Step("Broken plugins, without signals") { errors(Way.WITHOUT_SIGNALS) },
            pluginStep("Plugins, interpreted", Way.INTERPRETED),
            Step("Broken plugins, interpreted") { errors(Way.INTERPRETED) },
            Step("Plugins, compiled and kept on disk") {
                val cache = File(app.cacheDir, "plugins").apply { deleteRecursively() }
                plugins(Way.COMPILED, cache) + "Again, from the disk:" + plugins(Way.COMPILED, cache)
            },
            Step("Cookies of the web view") { checkCookies(app) },
            Step("Video decoders") { withContext(Dispatchers.IO) { describeDecoders() } },
        ) +
            testVideos.map { video ->
                Step("Video: ${video.name}") { listOf(playVideo(app, video) { player.value = it }) }
            }

    private fun pluginStep(name: String, way: Way) = Step(name) { plugins(way, cache = null) }

    private fun readLast(): Progress {
        val report = if (reportFile.exists()) reportFile.readText() else ""
        return Progress(
            report = report,
            finished = report.isNotEmpty() && !stepFile.exists(),
            interrupted = stepFile.exists(),
        )
    }

    /** Starts from the beginning, or after the step that crashed. */
    fun start() {
        if (progress.value.step != null) return
        val crashed = if (progress.value.interrupted) stepFile.readText().toIntOrNull() else null
        if (crashed == null) reportFile.delete()
        else add("THE APP ENDED HERE")
        mutableProgress.value = Progress(step = "", report = readReport())
        app.scope.launch {
            for ((index, step) in steps.withIndex().drop((crashed ?: -1) + 1)) {
                stepFile.writeText("$index")
                add("\n${step.name}")
                mutableProgress.value = Progress(step = step.name, report = readReport())
                val lines =
                    try {
                        step.run()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        listOf("PROBLEM: $error")
                    } catch (error: LinkageError) {
                        // The core could not be loaded.
                        listOf("PROBLEM: $error")
                    }
                lines.forEach(::add)
                add("memory: ${memory()} MB")
            }
            stepFile.delete()
            add("\nFinished")
            mutableProgress.value = Progress(report = readReport(), finished = true)
        }
    }

    private fun readReport() = if (reportFile.exists()) reportFile.readText() else ""

    private fun add(line: String) = reportFile.appendText(line + "\n")

    private suspend fun plugins(way: Way, cache: File?): List<String> =
        withContext(Dispatchers.Default) {
            val names = listOf("lewdex", "pornhub", "xhamster")
            measurePlugins(way, cache?.path, names.map { app.readPlugin(it) }).map { it.describe() }
        }

    private suspend fun errors(way: Way): List<String> =
        withContext(Dispatchers.Default) {
            val wasm = app.assets.open("test_plugin.wasm").use { it.readBytes() }
            measureErrors(way, wasm).map { it.describe() }
        }
}

private fun Context.readPlugin(name: String): PluginFiles {
    val folder = "plugins/$name"
    fun read(file: String) = assets.open("$folder/$file").use { it.readBytes() }
    val pages = assets.list(folder).orEmpty().filter { it != "$name.wasm" }
    return PluginFiles(name, read("$name.wasm"), pages.associateWith { read(it).decodeToString() })
}

private fun Measured.describe(): String {
    val time = "$what: ${(milliseconds * 10).roundToInt() / 10.0} ms"
    return problem?.let { "PROBLEM: $time, $it" } ?: time
}

private fun panic(): String =
    try {
        panicOnPurpose()
        "PROBLEM: a panic was not noticed"
    } catch (_: InternalException) {
        "a panic becomes an exception"
    }

/** What the app uses, with its libraries, in MB. */
private fun memory(): Int = Debug.MemoryInfo().also(Debug::getMemoryInfo).totalPss / 1024

private fun describePhone(): List<String> {
    val webView = WebView.getCurrentWebViewPackage()
    return listOf(
        "${Build.MANUFACTURER} ${Build.MODEL}, ${Build.SOC_MODEL}",
        "Android ${Build.VERSION.RELEASE}, patch ${Build.VERSION.SECURITY_PATCH}",
        "web view: ${webView?.packageName} ${webView?.versionName}",
    )
}
