package io.github.ladysharkyshark.curiosa.test

import android.content.Intent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Rule
import org.junit.rules.TestName
import org.junit.runner.RunWith

const val APP = "io.github.ladysharkyshark.curiosa.sample"

/** What a person does with the app, for the tests. */
@RunWith(AndroidJUnit4::class)
abstract class UsesApp {
    protected val instrumentation = InstrumentationRegistry.getInstrumentation()
    protected val device = UiDevice.getInstance(instrumentation)

    @get:Rule val test = TestName()

    protected fun startApp() {
        val context = instrumentation.context
        val app = requireNotNull(context.packageManager.getLaunchIntentForPackage(APP))
        context.startActivity(app.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
    }

    /**
     * Slow emulators can ask whether to close Android's own System UI, which covers every app until someone answers.
     * The same question about Curiosa stays open, because the test should fail then.
     */
    private fun keepSystemUi(): Boolean {
        if (!device.hasObject(By.text("System UI isn't responding"))) return false
        device.findObject(By.res("android:id/aerr_wait"))?.click()
        return true
    }

    protected fun find(what: BySelector, seconds: Int = 15): UiObject2 {
        val wait = { device.wait(Until.findObject(what), seconds * 1000L) }
        val found = wait() ?: if (keepSystemUi()) wait() else null
        if (found != null) return found
        screenshot("problem-${test.methodName}")
        throw AssertionError("there is no $what")
    }

    /** Android's question about a permission. It ignores touches while it opens, for longer on slow computers. */
    protected fun allow() {
        val button = By.res("com.android.permissioncontroller:id/permission_allow_button")
        find(button)
        for (step in 1..10) {
            try {
                device.findObject(button)?.click()
            } catch (_: StaleObjectException) {
                // It closed in between.
            }
            if (device.wait(Until.gone(button), 2_000)) return
        }
        screenshot("problem-${test.methodName}")
        throw AssertionError("Android's question is still open")
    }

    /** The controls of the video hide after 3 seconds, so they can be gone before the press. */
    protected fun pressControl(words: String, result: BySelector) {
        for (step in 1..10) {
            try {
                val button = device.wait(Until.findObject(By.desc(words)), 1_000)
                if (button == null) {
                    pressIcon("Video")
                    continue
                }
                button.click()
            } catch (_: StaleObjectException) {
                // They hid in between.
            }
            if (device.wait(Until.hasObject(result), 2_000)) return
        }
        find(result)
    }

    /** Pauses a short, because its words and buttons fade out while it plays. */
    protected fun pauseShort() {
        val options = By.desc("Show the options")
        for (step in 1..5) {
            if (!device.hasObject(options)) {
                find(By.res("playing short")).click()
                find(options)
            }
            find(By.res("playing short")).click()
            // If they faded just before, that only brought them back.
            if (!device.wait(Until.gone(options), 6_000)) return
        }
        screenshot("problem-${test.methodName}")
        throw AssertionError("the short doesn't pause")
    }

    /** Past the first page of a new app. */
    protected fun goOn() = find(By.text("I'm an adult. Show me"), 60).click()

    protected fun openMenu() = pressControl("Quality, speed, and subtitles", By.text("Speed"))

    protected fun press(words: String) = find(By.text(words)).click()

    protected fun pressIcon(words: String) = find(By.desc(words)).click()

    /** Scrolls down until there is something with these words. */
    protected fun scrollTo(words: String) {
        val (width, height) = device.displayWidth to device.displayHeight
        for (step in 1..10) {
            if (device.wait(Until.hasObject(By.textContains(words)), 2_000)) {
                // A tap while it still moves would only stop it.
                Thread.sleep(1_000)
                return
            }
            device.swipe(width / 2, height * 2 / 3, width / 2, height / 3, 25)
        }
        find(By.textContains(words))
    }

    /** After the animations. `test.sh` copies them to `android/app/build/screenshots`. */
    protected fun screenshot(name: String) {
        Thread.sleep(1_500)
        device.executeShellCommand("screencap -p /data/local/tmp/curiosa-$name.png")
    }

    /** With keys, as if a keyboard was connected. */
    protected fun search(words: String) {
        press("Search")
        find(By.clazz("android.widget.EditText").focused(true))
        device.executeShellCommand("input text $words")
        find(By.clazz("android.widget.EditText").text(words))
        device.pressEnter()
    }

    /** Opens the first video of the list, and waits until it plays. */
    protected fun watch() {
        find(By.textStartsWith("Ann of Alpha")).click()
        find(By.text("Related"))
        find(By.res("playing"), 30)
    }
}
