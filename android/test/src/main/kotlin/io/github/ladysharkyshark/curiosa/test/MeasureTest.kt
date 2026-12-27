package io.github.ladysharkyshark.curiosa.test

import android.content.Intent
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith

private const val APP = "io.github.ladysharkyshark.curiosa.trial"

@RunWith(AndroidJUnit4::class)
class MeasureTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @Test
    fun everythingWorks() {
        val context = instrumentation.context
        val app = requireNotNull(context.packageManager.getLaunchIntentForPackage(APP))
        context.startActivity(app.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
        val start = device.wait(Until.findObject(By.text("Measure")), 60_000)
        assertNotNull("the app did not open", start)
        screenshot("start")
        start.click()

        if (device.wait(Until.hasObject(By.textStartsWith("Now: Video: H.264, 1080p")), 14 * 60_000)) {
            // In the middle of the video.
            Thread.sleep(4_000)
            screenshot("video")
        }

        val finished = device.wait(Until.hasObject(By.text("Share the result")), 5 * 60_000)
        screenshot("end")
        val report = device.findObject(By.textContains("The phone\n"))?.text.orEmpty()
        report.lines().forEach { Log.i("Measured", it) }
        assertNotNull("it did not finish:\n$report", finished.takeIf { it })
        assertFalse(report, report.contains("PROBLEM"))
        assertFalse(report, report.contains("THE APP ENDED"))
    }

    /** `test.sh` copies them to `android/app/build/screenshots`. */
    private fun screenshot(name: String) {
        device.executeShellCommand("screencap -p /data/local/tmp/curiosa-$name.png")
    }
}
