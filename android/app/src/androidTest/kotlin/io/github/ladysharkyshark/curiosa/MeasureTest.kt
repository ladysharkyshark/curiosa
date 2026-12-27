package io.github.ladysharkyshark.curiosa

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

/** Uses the app like a person, because R8 has renamed what is inside. */
@RunWith(AndroidJUnit4::class)
class MeasureTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @Test
    fun everythingWorks() {
        val context = instrumentation.targetContext
        val app = requireNotNull(context.packageManager.getLaunchIntentForPackage(context.packageName))
        context.startActivity(app.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TASK))
        val start = device.wait(Until.findObject(By.text("Measure")), 60_000)
        assertNotNull("the app did not open", start)
        start.click()

        val finished = device.wait(Until.hasObject(By.text("Share the result")), 15 * 60_000)
        val report = device.findObject(By.textContains("The phone\n"))?.text.orEmpty()
        report.lines().forEach { Log.i("Measured", it) }
        assertNotNull("it did not finish:\n$report", finished.takeIf { it })
        assertFalse(report, report.contains("PROBLEM"))
        assertFalse(report, report.contains("THE APP ENDED"))
    }
}
