package io.github.ladysharkyshark.curiosa.test

import android.content.Intent
import android.graphics.Region
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.view.accessibility.AccessibilityWindowInfo
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import java.util.regex.Pattern
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

private const val VIEW = Intent.ACTION_VIEW
private const val BROWSABLE = Intent.CATEGORY_BROWSABLE

/** Uses the app with the made-up sites, like a person. */
class AppTest : UsesApp() {
    @Before
    fun openApp() {
        // A test that failed can have left Android's notifications open.
        device.executeShellCommand("cmd statusbar collapse")
        device.executeShellCommand("pm clear $APP")
        startApp()
        goOn()
        find(By.text("Recommended"), 60)
    }

    /** A new app shows nothing of the sites before someone goes on, also if a link opens it. */
    @Test
    fun welcome() {
        device.executeShellCommand("pm clear $APP")
        startApp()
        find(By.text("This app is for adults only"), 60)
        screenshot("welcome")
        assertFalse(device.hasObject(By.text("Recommended")))
        press("Beta")
        // It is saved in the background.
        Thread.sleep(1_000)

        device.executeShellCommand("am force-stop $APP")
        allowLinks()
        openLink("https://alpha.test/video/adaptive-5")
        find(By.text("This app is for adults only"), 60)
        Thread.sleep(2_000)
        assertFalse(device.hasObject(By.text("Related")))
        goOn()
        find(By.text("Related"), 60)

        // It never comes again, and Beta stays off.
        Thread.sleep(1_000)
        device.executeShellCommand("am force-stop $APP")
        startApp()
        find(By.text("Recommended"), 60)
        press("Popular")
        find(By.textStartsWith("Ann of Alpha"))
        assertFalse(device.hasObject(By.textStartsWith("Ann of Beta")))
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
        // The words and buttons fade out, and a touch brings them back.
        val options = By.desc("Show the options")
        assertTrue("they stay", device.wait(Until.gone(options), 15_000))
        screenshot("faded-short")
        assertFalse("a word stays", device.hasObject(By.text("Subscribe")))
        find(By.res("playing short")).click()
        find(options)
        screenshot("shorts")
        pauseShort()
        pressIcon("Show the options")
        find(By.text("Playlist"))
        find(By.text("Unmute")).click()
        find(By.text("Mute"))
        screenshot("options-of-a-short")
        // A touch beside the open buttons only closes them, and the next one lets it go on.
        find(By.res("playing short")).click()
        assertTrue("the options stay", device.wait(Until.gone(By.text("Playlist")), 5_000))
        find(options)
        find(By.res("playing short")).click()
        assertTrue("they stay", device.wait(Until.gone(options), 15_000))
        // To its end, and to the next one, which has to be asked for if it is from Beta.
        Thread.sleep(8_000)
        val (width, height) = device.displayWidth to device.displayHeight
        device.swipe(width / 3, height * 2 / 3, width / 3, height / 4, 15)
        device.waitForIdle()
        find(By.res("playing short"), 30)
        screenshot("next-short")

        // It stays there while someone looks for a place, and its page goes on from that. They are 5 seconds long.
        pauseShort()
        val line = find(By.desc("Position")).visibleBounds
        val place = { part: Int -> line.left + line.width() * part / 10 }
        device.swipe(place(2), line.centerY(), place(9), line.centerY(), 25)
        screenshot("place-in-a-short")
        assertTrue("still in Shorts", device.hasObject(By.res("playing short")))
        // Its title.
        find(By.text(Pattern.compile("Come closer|Those spots, though|Red dress, no plans"))).click()
        find(By.text("0:04"))
        find(By.desc("Play"))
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

    /**
     * Those from Beta have an intro, which the player leaves out each time. If it stops at the end for that, it has to
     * load the start again.
     */
    @Test
    fun aShortWithAnIntroRepeats() {
        press("Shorts")
        for (step in 1..6) {
            find(By.res("playing short"), 30)
            pauseShort()
            // Only the ones from Alpha have niches.
            if (!device.hasObject(By.text("Slippers"))) break
            val (width, height) = device.displayWidth to device.displayHeight
            device.swipe(width / 3, height * 2 / 3, width / 3, height / 4, 15)
            device.waitForIdle()
        }
        find(By.res("playing short")).click()
        Thread.sleep(10_000)
        press("Home")
        pressIcon("Settings")
        scrollTo("What Curiosa did")
        press("Log")
        find(By.textContains("beta: the short starts again"))
        screenshot("log-of-a-short")
        val ends = device.hasObject(By.textContains("beta: the player is at the end"))
        assertFalse("it stops at the end", ends)
    }

    /** Follows niches from a short, and from the page to find them. */
    @Test
    fun niches() {
        press("Shorts")
        find(By.res("playing short"), 30)
        pauseShort()
        find(By.textStartsWith("Follow some niches."))
        screenshot("invitation-to-niches")
        // Only Alpha has them, and it isn't always the first one.
        if (!device.wait(Until.hasObject(By.text("Slippers")), 3_000)) {
            val (width, height) = device.displayWidth to device.displayHeight
            device.swipe(width / 3, height * 2 / 3, width / 3, height / 4, 15)
            device.waitForIdle()
            find(By.res("playing short"), 30)
            pauseShort()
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

    /** Another app opens or shares an address. */
    private fun send(intent: Intent) {
        intent.setClassName(APP, "io.github.ladysharkyshark.curiosa.MainActivity")
        instrumentation.context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun share(words: String) =
        send(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, words))

    /** What someone does in Android's settings. */
    private fun allowLinks() {
        device.executeShellCommand("pm set-app-links-user-selection --user 0 --package $APP true all")
    }

    private fun openLink(address: String) =
        device.executeShellCommand("am start -a $VIEW -c $BROWSABLE -d $address")

    @Test
    fun linksFromOtherApps() {
        // The filters for the real sites, without opening anything.
        allowLinks()
        // Without the second category, Android ignores what someone allowed. When an app opens a link, it adds that.
        val resolve = "cmd package resolve-activity --brief -a $VIEW -c $BROWSABLE -c ${Intent.CATEGORY_DEFAULT}"
        val opens = { address: String -> APP in device.executeShellCommand("$resolve -d $address") }
        for (address in
            listOf(
                "https://www.pornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5",
                "https://pornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5",
                "http://de.pornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5",
                "https://www.pornhub.com/shorties/ph5f0c1a2b3d4e5",
                "https://www.redgifs.com/watch/samplevideoone",
                "https://xhamster.com/videos/a-title-xhAb12",
                "https://de.xhamster.com/shorts/a-title-xhAb12",
                "https://www.xvideos.com/video.abc123/a_title",
                "https://www.xvideos.com/video123/a_title",
            )) assertTrue(address, opens(address))
        for (address in
            listOf(
                "https://www.pornhub.com/",
                "https://www.pornhub.com/model/someone",
                "https://www.redgifs.com/users/someone",
                "https://xhamster.com/categories",
                "https://www.xvideos.com/videos-i-like",
                "https://notpornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5",
            )) assertFalse(address, opens(address))

        openLink("https://alpha.test/video/adaptive-5")
        find(By.text("Related"))
        find(By.res("playing"), 30)
        screenshot("link")

        // Also from Android's small window.
        device.pressHome()
        Thread.sleep(3_000)
        share("A title https://alpha.test/video/slow-3.")
        find(By.text("Related"))
        find(By.text("Download"))
        val windows = device.executeShellCommand("dumpsys activity activities")
        assertFalse("the small window is still there", "mWindowingMode=pinned" in windows)

        share("https://beta.test/creator/bea")
        find(By.text("Subscribe"))
        // Nothing opens, and the page is still there.
        share("https://elsewhere.test/")
        Thread.sleep(2_000)
        assertTrue(device.hasObject(By.text("Subscribe")))
        screenshot("unknown-link")

        // The browser gets what no site knows.
        send(Intent(Intent.ACTION_VIEW, Uri.parse("https://elsewhere.test/")))
        assertTrue("it stays open", device.wait(Until.gone(By.pkg(APP)), 10_000))
        screenshot("browser")

        startApp()
        pressIcon("Settings")
        press("Open links to videos")
        find(By.text("alpha.test"))
        screenshot("allow-links")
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

            // A link doesn't get past it.
            device.executeShellCommand("am force-stop $APP")
            allowLinks()
            openLink("https://alpha.test/video/adaptive-5")
            enterPin()
            find(By.text("Related"), 60)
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

    /**
     * Looks at the login page after a login, and lets it show a check for humans. In the emulator, the web view
     * sometimes shows a page, but doesn't tell tests what is on it. Then opening it again helps.
     */
    private fun newVisit() {
        repeat(6) {
            press("Log in")
            // The web view has forgotten the login.
            val isNew = device.wait(Until.hasObject(By.text("Nobody is logged in.")), 15_000)
            if (isNew && device.wait(Until.hasObject(By.text("Seen as a computer.")), 5_000)) {
                press("Show a check")
                // The check sees what this is, so the web view says it too.
                if (device.wait(Until.hasObject(By.text("Seen as a phone.")), 10_000)) return
            }
            device.pressBack()
            find(By.text("Log in"))
        }
        throw AssertionError("the login page never showed that it is on a phone")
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
        newVisit()
        device.pressBack()

        find(By.text("Log in"))
        device.pressBack()
        press("Gamma")
        find(By.desc("Server")).click()
        type("192.168.7.7")
        // Android's question about the home network, which older versions don't have.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN) allow()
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
        scrollTo("About Curiosa")
        press("About Curiosa")
        find(By.text(Pattern.compile("Version [0-9].*")))
        find(By.text("Source code"))
        screenshot("about")
        press("Licenses")
        find(By.textContains("AboutLibraries Core"))
        screenshot("licenses")
    }
}
