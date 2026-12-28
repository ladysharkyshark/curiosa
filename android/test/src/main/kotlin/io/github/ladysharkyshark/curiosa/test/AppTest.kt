package io.github.ladysharkyshark.curiosa.test

import android.content.Intent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

private const val APP = "io.github.ladysharkyshark.curiosa.sample"

/** Uses the app with the made-up sites, like a person. */
@RunWith(AndroidJUnit4::class)
class AppTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @Before
    fun openApp() {
        device.executeShellCommand("pm clear $APP")
        device.executeShellCommand("logcat -c")
        val context = instrumentation.context
        val app = requireNotNull(context.packageManager.getLaunchIntentForPackage(APP))
        context.startActivity(app.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
        find(By.text("Recommended"), 60)
    }

    private fun find(what: BySelector, seconds: Int = 15): UiObject2 {
        val found = device.wait(Until.findObject(what), seconds * 1000L)
        if (found == null) screenshot("problem")
        assertNotNull("there is no $what", found)
        return found
    }

    private fun press(words: String) = find(By.text(words)).click()

    private fun pressIcon(words: String) = find(By.desc(words)).click()

    /** After the animations. `test.sh` copies them to `android/app/build/screenshots`. */
    private fun screenshot(name: String) {
        Thread.sleep(1_500)
        device.executeShellCommand("screencap -p /data/local/tmp/curiosa-$name.png")
    }

    private fun search(words: String) {
        find(By.desc("Search all sites")).text = words
        device.pressEnter()
    }

    /** Opens the first video of the list, and waits until it plays. */
    private fun watch() {
        find(By.textStartsWith("Ann of Alpha")).click()
        find(By.text("Related"))
        waitForPicture()
    }

    private fun waitForPicture() {
        repeat(60) {
            if ("a picture" in device.executeShellCommand("logcat -d -s Curiosa curiosa_android")) return
            if ("a picture" in device.executeShellCommand("logcat -d")) return
            Thread.sleep(500)
        }
        screenshot("problem")
        throw AssertionError("the video never had a picture")
    }

    @Test
    fun listsAndSearch() {
        find(By.textStartsWith("Ann of Alpha"))
        screenshot("home")
        press("Popular")
        find(By.textStartsWith("Ann of Beta"))

        press("Search")
        search("window")
        find(By.textStartsWith("Ann of Alpha"))
        screenshot("search")
        press("Length")
        find(By.desc("Chosen"))
        screenshot("filter")
        device.pressBack()

        press("Search")
        search("blocked")
        find(By.textStartsWith("Ann of Alpha"))
        screenshot("blocked")
        // The core of one site breaks, and the app goes on.
        press("Search")
        search("panic")
        find(By.textStartsWith("Ann of Beta"))
        assertTrue(device.hasObject(By.pkg(APP)))
    }

    @Test
    fun videos() {
        watch()
        screenshot("video")
        press("Comments")
        find(By.textContains("repl"))
        screenshot("comments")
        // The page of its creator, with the video small below it.
        device.findObject(By.text("Ann of Alpha")).click()
        find(By.desc("Close"))
        screenshot("creator")
        press("Home")
        screenshot("small")

        // Large again, and then on the whole screen.
        find(By.desc("Close")).parent.click()
        find(By.text("Related"))
        find(By.desc("Video"))
        if (!device.hasObject(By.desc("Full screen"))) pressIcon("Video")
        pressIcon("Quality, speed and subtitles")
        find(By.text("Automatic"))
        screenshot("menu")
        device.pressBack()
        device.wait(Until.gone(By.text("Automatic")), 5_000)
        if (!device.hasObject(By.desc("Full screen"))) pressIcon("Video")
        pressIcon("Full screen")
        find(By.desc("Leave full screen"))
        screenshot("fullscreen")
        device.pressBack()
        find(By.text("Related"))

        // Android's small window, only with the video.
        device.pressHome()
        screenshot("window")
        val windows = device.executeShellCommand("dumpsys activity activities")
        assertTrue("there is no small window", "pinned" in windows)
    }

    @Test
    fun historyAndSettings() {
        watch()
        // It counts as watched near its end.
        Thread.sleep(22_000)
        device.pressBack()
        find(By.desc("Close")).click()
        find(By.desc("Watched"))
        press("History")
        find(By.text("Today"))
        screenshot("history")

        press("Home")
        pressIcon("Settings")
        find(By.text("Hide AI videos"))
        screenshot("settings")
        val page = find(By.scrollable(true))
        page.fling(Direction.DOWN)
        press("Log")
        find(By.desc("Share the log"))
        screenshot("log")
    }
}
