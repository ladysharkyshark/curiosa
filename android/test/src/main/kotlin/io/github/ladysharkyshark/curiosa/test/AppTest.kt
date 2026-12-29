package io.github.ladysharkyshark.curiosa.test

import android.content.Intent
import android.graphics.Region
import android.os.SystemClock
import android.view.accessibility.AccessibilityWindowInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestName
import org.junit.runner.RunWith

private const val APP = "io.github.ladysharkyshark.curiosa.sample"

/** Uses the app with the made-up sites, like a person. */
@RunWith(AndroidJUnit4::class)
class AppTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @get:Rule val test = TestName()

    @Before
    fun openApp() {
        // A test that failed can have left Android's notifications open.
        device.executeShellCommand("cmd statusbar collapse")
        device.executeShellCommand("pm clear $APP")
        startApp()
        find(By.text("Recommended"), 60)
    }

    private fun startApp() {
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

    private fun find(what: BySelector, seconds: Int = 15): UiObject2 {
        val wait = { device.wait(Until.findObject(what), seconds * 1000L) }
        val found = wait() ?: if (keepSystemUi()) wait() else null
        if (found != null) return found
        screenshot("problem-${test.methodName}")
        throw AssertionError("there is no $what")
    }

    /** Android's question about a permission. It ignores touches while it opens, for longer on slow computers. */
    private fun allow() {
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
    private fun pressControl(words: String, result: BySelector) {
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

    private fun openMenu() = pressControl("Quality, speed, and subtitles", By.text("Speed"))

    private fun press(words: String) = find(By.text(words)).click()

    private fun pressIcon(words: String) = find(By.desc(words)).click()

    /** Scrolls down until there is something with these words. */
    private fun scrollTo(words: String) {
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
    private fun screenshot(name: String) {
        Thread.sleep(1_500)
        device.executeShellCommand("screencap -p /data/local/tmp/curiosa-$name.png")
    }

    /** With keys, as if a keyboard was connected. */
    private fun search(words: String) {
        press("Search")
        find(By.clazz("android.widget.EditText").focused(true))
        device.executeShellCommand("input text $words")
        find(By.clazz("android.widget.EditText").text(words))
        device.pressEnter()
    }

    /** Opens the first video of the list, and waits until it plays. */
    private fun watch() {
        find(By.textStartsWith("Ann of Alpha")).click()
        find(By.text("Related"))
        find(By.res("playing"), 30)
    }

    @Test
    fun listsAndSearch() {
        find(By.textStartsWith("Ann of Alpha"))
        screenshot("home")
        press("Popular")
        find(By.textStartsWith("Ann of Beta"))

        search("window")
        find(By.textStartsWith("Ann of Alpha"))
        screenshot("search")
        press("Length")
        find(By.desc("Chosen"))
        screenshot("filter")
        device.pressBack()

        search("https://elsewhere.test/")
        find(By.text("This is not an address that Curiosa knows."))
        device.pressBack()

        search("blocked")
        find(By.textStartsWith("Ann of Alpha"))
        find(By.textContains("verify your age"))
        screenshot("blocked")
        // The core of one site breaks, and the app goes on.
        search("panic")
        find(By.textStartsWith("Ann of Beta"))
        assertTrue(device.hasObject(By.pkg(APP)))
    }

    /** From an address, nothing is known about it but the problem. */
    @Test
    fun aVideoThatIsGone() {
        search("https://alpha.test/video/gone-5")
        find(By.text("Try again"))
        screenshot("gone")
        assertFalse(device.hasObject(By.text("Related")))
        assertFalse(device.hasObject(By.text("Mark as AI")))
        device.pressBack()
        find(By.text("Library"))
        device.waitForIdle()
        assertFalse(device.hasObject(By.desc("Close")))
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

        // A slow finger on the title brings it back, and never leaves it halfway.
        val row = find(By.desc("Close")).visibleCenter.y
        device.swipe(device.displayWidth / 2, row, device.displayWidth / 2, device.displayHeight / 4, 60)
        find(By.text("Related"))
        find(By.desc("Video"))
        assertTrue("it hangs", device.wait(Until.gone(By.desc("Close")), 5_000))
        device.pressBack()

        // Large again, and then on the whole screen.
        device.click(100, find(By.desc("Close")).visibleCenter.y)
        find(By.text("Related"))
        find(By.desc("Video"))
        openMenu()
        // The site's automatic stream doesn't work, so it plays another one.
        find(By.text("Automatic"))
        screenshot("menu")
        device.pressBack()
        device.wait(Until.gone(By.text("Automatic")), 5_000)
        pressControl("Fullscreen", By.desc("Leave fullscreen"))
        screenshot("fullscreen")
        device.pressBack()
        find(By.text("Related"))

        // Android's small window, only with the video. It has to play for that, and it is short.
        if (!device.hasObject(By.desc("Fullscreen"))) pressIcon("Video")
        device.findObject(By.desc("Play"))?.click()
        device.pressHome()
        screenshot("window")
        val windows = device.executeShellCommand("dumpsys activity activities")
        assertTrue("there is no small window", "pinned" in windows)
    }

    /** They play again and again, without sound at first, and have a history of their own. */
    @Test
    fun shorts() {
        press("Shorts")
        find(By.res("playing short"), 30)
        find(By.text("Unmute")).click()
        find(By.text("Mute"))
        find(By.text("Playlist"))
        screenshot("shorts")
        // To its end, and to the next one, which has to be asked for if it is from Beta.
        Thread.sleep(8_000)
        val (width, height) = device.displayWidth to device.displayHeight
        device.swipe(width / 3, height * 2 / 3, width / 3, height / 4, 15)
        device.waitForIdle()
        find(By.res("playing short"), 30)
        screenshot("next-short")

        press("Comments and more")
        // The tall video leaves little room for its page.
        scrollTo("Related")
        find(By.res("playing"), 30)
        screenshot("page-of-a-short")
        device.pressBack()
        find(By.res("playing short"), 30)
        assertFalse("only one video plays", device.hasObject(By.desc("Close")))

        press("Library")
        press("History")
        find(By.textStartsWith("Videos that you watch"))
        press("Shorts")
        find(By.text("Today"))
        screenshot("history-of-shorts")
    }

    /** Follows niches from a short, and from the page to find them. */
    @Test
    fun niches() {
        press("Shorts")
        find(By.res("playing short"), 30)
        find(By.textStartsWith("Follow some niches."))
        screenshot("invitation-to-niches")
        // Only Alpha has them, and it isn't always the first one.
        if (!device.wait(Until.hasObject(By.text("Slippers")), 3_000)) {
            val (width, height) = device.displayWidth to device.displayHeight
            device.swipe(width / 3, height * 2 / 3, width / 3, height / 4, 15)
        }
        press("Slippers")
        find(By.text("Niches of this short"))
        // The first one in the list.
        press("Follow")
        find(By.text("Following"))
        screenshot("niches-of-a-short")
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.text("Niches of this short")), 5_000))

        press("Subscriptions")
        press("1 niche")
        find(By.text("Following"))
        // The tab still slides in, and the button would be missed.
        Thread.sleep(1_000)
        press("Find niches")
        find(By.text("Greenhouse"))
        screenshot("find-niches")
        find(By.desc("Search niches")).click()
        device.executeShellCommand("input text night")
        device.pressEnter()
        assertTrue(device.wait(Until.gone(By.text("Greenhouse")), 5_000))
        press("Night bloomers")
        find(By.text("What belongs in it, in a sentence."))
        press("Follow")
        find(By.text("Following"))
        screenshot("niche")
        device.pressBack()
        device.pressBack()
        press("2 niches")
        screenshot("followed-niches")
    }

    /** Follows a creator, and puts one video into a playlist and into the downloads. */
    @Test
    fun keeping() {
        watch()
        press("Subscribe")
        find(By.text("Subscribed"))
        press("Add to playlist")
        press("New playlist")
        find(By.clazz("android.widget.EditText").focused(true))
        device.executeShellCommand("input text Evening")
        press("Create")
        find(By.text("Evening"))
        screenshot("playlists")
        device.pressBack()
        device.wait(Until.gone(By.text("Evening")), 5_000)
        press("Download")
        // Android's question about notifications.
        allow()
        find(By.text("Downloaded"), 60)
        screenshot("kept")
        device.pressBack()
        pressIcon("Close")

        press("Subscriptions")
        find(By.text("Nothing new"))
        screenshot("subscriptions")
        press("1 creator")
        find(By.text("Kept on this phone. A site only knows about them if you turn that on in its settings."))
        screenshot("creators")

        press("Library")
        find(By.text("Evening"))
        screenshot("library")
        press("Evening")
        press("Play all")
        find(By.res("playing"), 30)
        device.pressBack()
        pressIcon("Close")
        screenshot("playlist")
        pressIcon("Remove")
        find(By.textStartsWith("This playlist is empty."))
        press("Delete…")
        press("Delete playlist")
        find(By.text("New playlist"))
        assertTrue(device.wait(Until.gone(By.text("Evening")), 5_000))

        press("Downloads")
        find(By.text("Save a copy"))
        screenshot("downloads")
        press("Delete…")
        press("Delete the file")
        find(By.text("The page of every video has a button to download it."))
    }

    @Test
    fun automaticQuality() {
        search("https://alpha.test/video/adaptive-5")
        find(By.text("Related"))
        find(By.desc("Video"))
        openMenu()
        find(By.text("Automatic, 1080p"))
        screenshot("automatic")
    }

    /** Each part of this one needs 15 seconds, and they are downloaded at the same time. */
    @Test
    fun downloadsGoOnOutsideOfTheApp() {
        search("https://alpha.test/video/slow-3")
        press("Download")
        allow()
        device.wait(Until.hasObject(By.textStartsWith("Downloading")), 5_000)
        device.pressHome()
        Thread.sleep(3_000)
        val jobs = device.executeShellCommand("dumpsys jobscheduler $APP")
        assertTrue("there is no job", "$APP/io.github.ladysharkyshark.curiosa.DownloadJob" in jobs)
        device.openNotification()
        find(By.text("Downloading 1 video"))
        screenshot("notification")
        device.pressBack()
        Thread.sleep(25_000)
        startApp()
        // The page of the video is still open, above everything else.
        find(By.text("Downloaded"))
        device.pressBack()
        press("Library")
        press("Downloads")
        // It has no time to go on now.
        find(By.text("Save a copy"), 3)
    }

    @Test
    fun aDownloadGoesOnAfterTheAppWasEnded() {
        search("https://alpha.test/video/slow-4")
        press("Download")
        allow()
        find(By.textStartsWith("Downloading"))
        Thread.sleep(2_000)
        device.executeShellCommand("am force-stop $APP")
        startApp()
        press("Library")
        press("Downloads")
        find(By.text("Save a copy"), 40)
    }

    @Test
    fun aPluginFromARepo() {
        pressIcon("Settings")
        scrollTo("Add a site")
        press("Add a site")
        // Its hint.
        scrollTo("Address of a Git repository")
        find(By.desc("Address of a Git repository")).click()
        type("repo.test")
        find(By.textStartsWith("Added."))
        find(By.text("Extra"))
        assertFalse("the address is still there", device.hasObject(By.text("repo.test").clazz("android.widget.EditText")))
        press("Install")
        // It is compiled, which takes a while in an emulator.
        find(By.textContains("author's key"), 60)
        screenshot("install")
        // The page behind the question has a button with the same words, higher up.
        device.findObjects(By.text("Install")).maxBy { it.visibleCenter.y }.click()
        find(By.text("Installed."), 60)
        assertFalse("it is still offered", device.hasObject(By.text("Extra")))
        screenshot("installed")
    }

    /** Bea has a new video each time that someone asks for her page. */
    @Test
    fun newVideos() {
        search("https://beta.test/creator/bea")
        press("Subscribe")
        find(By.text("Subscribed"))
        press("Subscriptions")
        find(By.text("Nothing new"))
        press("Home")
        // A site is left alone for 5 seconds after someone opened something on it. The first check is after
        // that, and the next one has to begin after this one.
        Thread.sleep(8_000)
        press("Subscriptions")
        find(By.text("1 new"), 30)
        screenshot("new")
        press("Mark all as seen")
        find(By.text("Nothing new"))
    }

    @Test
    fun previewsAndIncognito() {
        val card = find(By.textStartsWith("Ann of Alpha"))
        val place = card.visibleCenter
        device.swipe(place.x, place.y, place.x, place.y, 200)
        screenshot("preview")
        assertFalse("it opened the video", device.hasObject(By.text("Related")))

        pressIcon("Settings")
        scrollTo("Go incognito")
        press("Go incognito")
        // On this page, the words are at the top, which isn't visible now.
        device.pressBack()
        find(By.text("You're incognito."))
        screenshot("incognito")
        watch()
        Thread.sleep(12_000)
        // Nothing can be kept.
        assertFalse(device.hasObject(By.text("Add to playlist")))
        device.pressBack()
        press("Leave")
        assertTrue(device.wait(Until.gone(By.text("You're incognito.")), 5_000))
        assertFalse("the video is still there", device.hasObject(By.desc("Close")))
        press("Library")
        press("History")
        find(By.text("Videos that you watch appear here."))
    }

    /** The emulator has no screen lock at first, so this gives it one for a moment. */
    @Test
    fun lock() {
        try {
            pressIcon("Settings")
            scrollTo("Lock Curiosa")
            press("Lock Curiosa")
            find(By.textStartsWith("The phone has no screen lock."))
            device.executeShellCommand("locksettings set-pin 1234")
            press("Lock Curiosa")
            enterPin()
            // The setting is saved in the background.
            Thread.sleep(1_000)
            device.executeShellCommand("am force-stop $APP")
            startApp()
            enterPin()
            find(By.text("Recommended"), 60)
            screenshot("unlocked")
        } finally {
            device.executeShellCommand("locksettings clear --old 1234")
        }
    }

    private fun enterPin() {
        // Android's page has no text field that a test can see, only its title and keys.
        val question = By.pkg("com.android.systemui").text("Unlock")
        find(question)
        device.executeShellCommand("input text 1234")
        device.pressEnter()
        assertTrue("the PIN was wrong", device.wait(Until.gone(question), 10_000))
    }

    private fun type(words: String) {
        device.executeShellCommand("input text $words")
        device.pressEnter()
    }

    /** Between the keyboard and the button above it is no empty space. */
    private fun keyboardLeavesRoom() {
        // Emulators can have a keyboard of their own, and then none is on the screen.
        val setting = "secure show_ime_with_hard_keyboard"
        device.executeShellCommand("settings put $setting 1")
        try {
            find(By.clazz("android.widget.EditText")).click()
            val end = SystemClock.uptimeMillis() + 15_000
            var gap = Int.MAX_VALUE
            // It slides in, and the page with it.
            while (gap !in 0..device.displayWidth / 10 && SystemClock.uptimeMillis() < end) {
                Thread.sleep(500)
                val windows = InstrumentationRegistry.getInstrumentation().uiAutomation.windows
                val keyboard =
                    windows.find { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } ?: continue
                val covered = Region().also(keyboard::getRegionInScreen).bounds
                gap = covered.top - find(By.text("I'm logged in")).visibleBounds.bottom
            }
            screenshot("login-with-keyboard")
            assertTrue("$gap pixels are between them", gap in 0..device.displayWidth / 10)
            device.pressBack()
        } finally {
            device.executeShellCommand("settings put $setting 0")
        }
    }

    @Test
    fun logins() {
        // This list is open while the settings change.
        press("Popular")
        find(By.textStartsWith("Ann of Alpha"))
        pressIcon("Settings")
        press("Alpha")
        find(By.text("Log in on Alpha's own page, which opens here in the app."))
        press("Log in")
        // Nothing is asked before someone says so, and then the site has to agree.
        find(By.text("Log in as ann"), 60)
        screenshot("login")
        press("I'm logged in")
        find(By.textStartsWith("Nobody is logged in to Alpha there."))
        press("Log in as ann")
        find(By.text("Hello, ann."))
        keyboardLeavesRoom()
        press("I'm logged in")
        find(By.text("Logged in as ann"))
        screenshot("site")
        press("Log out")
        press("Log in")
        // The web view has forgotten it.
        find(By.text("Nobody is logged in."), 60)
        device.pressBack()

        find(By.text("Log in"))
        device.pressBack()
        press("Gamma")
        find(By.desc("Server")).click()
        type("192.168.7.7")
        // Android's question about the home network.
        allow()
        press("Loud")
        find(By.desc("Token")).click()
        type("wrong")
        find(By.textStartsWith("Gamma doesn't accept this token."))
        find(By.desc("Token")).click()
        type("good")
        find(By.text("Logged in as ann"))
        screenshot("server")
        device.pressBack()
        device.pressBack()
        scrollTo("Gamma")
    }

    @Test
    fun historyAndSettings() {
        watch()
        // It counts as watched near its end.
        Thread.sleep(22_000)
        device.pressBack()
        find(By.desc("Close")).click()
        find(By.desc("Watched"))
        press("Library")
        press("History")
        find(By.text("Today"))
        screenshot("history")

        press("Home")
        pressIcon("Settings")
        find(By.text("Hide AI videos"))
        screenshot("settings")
        scrollTo("Everything Curiosa remembers")
        screenshot("backup")
        scrollTo("What Curiosa did")
        press("Log")
        find(By.desc("Share the log"))
        screenshot("log")

        device.pressBack()
        scrollTo("Of the free software")
        press("Licenses")
        find(By.textContains("AboutLibraries Core"))
        screenshot("licenses")
    }
}
