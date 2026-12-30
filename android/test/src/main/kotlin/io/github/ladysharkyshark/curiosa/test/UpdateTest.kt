package io.github.ladysharkyshark.curiosa.test

import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import java.util.regex.Pattern
import org.junit.Assume.assumeTrue
import org.junit.Test

/**
 * Whether an update keeps what someone has. `test.sh --update` runs the first part in the last release, the second
 * one after the update. The words here have to be in both, so change them if the app does, and allow the old
 * ones until the next release.
 */
class UpdateTest : UsesApp() {
    private fun onlyFor(part: String) =
        assumeTrue(InstrumentationRegistry.getArguments().getString("update") == part)

    @Test
    fun before() {
        onlyFor("before")
        startApp()
        // Releases before 0.6.0 have no welcome.
        val goOn = By.text("I'm an adult. Show me")
        find(By.text(Pattern.compile("Recommended|I'm an adult. Show me")), 60)
        device.findObject(goOn)?.click()
        watch()
        press("Subscribe")
        find(By.text("Subscribed"))
        press("Add to playlist")
        press("New playlist")
        find(By.clazz("android.widget.EditText").focused(true))
        device.executeShellCommand("input text Evening")
        press("Create")
        find(By.text("Evening"))
        device.pressBack()
        device.wait(Until.gone(By.text("Evening")), 5_000)
        press("Download")
        allow()
        find(By.text("Downloaded"), 60)
        // Until the video is in the history.
        Thread.sleep(12_000)
        device.pressBack()
        pressIcon("Close")

        pressIcon("Settings")
        scrollTo("Quality")
        press("Quality")
        press("720p")
        find(By.text("720p"))
        // It is saved in the background.
        Thread.sleep(2_000)
    }

    @Test
    fun after() {
        onlyFor("after")
        startApp()
        find(By.text("Recommended"), 60)
        pressIcon("Settings")
        scrollTo("Quality")
        find(By.text("720p"))
        device.pressBack()

        press("Subscriptions")
        press("1 creator")
        find(By.text("Ann of Alpha"))
        press("Library")
        press("History")
        find(By.text("Today"))
        device.pressBack()
        press("Downloads")
        find(By.text("Save a copy"))
        device.pressBack()
        press("Evening")
        press("Play all")
        find(By.res("playing"), 30)
    }
}
