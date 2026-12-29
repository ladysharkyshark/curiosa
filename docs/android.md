# The Android app

The plan, from 2026-12-27, and what is built of it. Browsing and watching work: the start page, search,
creators, videos with their comments, history, a few settings and the log
([#36](https://github.com/ladysharkyshark/curiosa/issues/36)). So do the settings of sites, and logging in with
a token or the WebView, and plugins from repos ([#38](https://github.com/ladysharkyshark/curiosa/issues/38)),
subscriptions, playlists, favorites, downloads, export and import
([#37](https://github.com/ladysharkyshark/curiosa/issues/37)), incognito and the app lock. What the Linux app can do,
this one can too. It is [released](releasing.md) since 2026-12-29. CI tests updating from the last release.

The owner wants it made like [Obelus](https://github.com/ladysharkyshark/obelus), their music player for
Android, but with the look of our Linux app. Everything about Obelus here comes from its code and documents
at version 0.10.0, and from what its developers said they would do differently. Obelus has never played
video, so nothing about video could be taken from there.

## What we take from Obelus

| What | How it is there | In Curiosa |
|---|---|---|
| Tools | Kotlin, Compose, Navigation 3 and Media3, over a Rust core through UniFFI | The same |
| Build | Gradle runs `cargo-ndk` and generates the bindings. The flake has the SDK, the NDK and Gradle | The same, in a shell of its own, `nix develop .#android`, so that the Linux shell stays small |
| Android versions | Only 17 and newer, and only 64-bit ARM | 14 and newer, so that more people can use it, and only 64-bit ARM. See "Older versions of Android" |
| Structure | One module. One object holds what lives as long as the app. No view models, no framework that connects parts | The same, but that object is mostly our `Core` |
| Pages | One list of open pages, which Android can save. Tabs and a small player at the bottom, and the full player slides over them | The same. It is also what our sketches show |
| Within reach | Buttons near the thumb, few in the player, menus open at the bottom. Swiping down closes the player | The same, also where the Linux app has them at the top |
| Feels native | Android's back gesture, touch sizes, share sheet and file picker. System features before own code | The same |
| Other apps | Only trusted ones may control the player or read what plays | Stricter, see "Privacy" |
| Log | A page in the app shows the log, also after a crash, and shares it | The same, with the core's log in it, what someone opened, and what the video servers answered. So the owner can send it without a cable |
| Tests | Every fixed bug gets one. Tests in the emulator use the whole app, and wait for a result instead of a time | The same, but few in the emulator, because our logic is in Rust |
| Updates | A test installs the last release, fills it, updates, and compares | The same, as a person would: it fills the last release, updates it, and looks. Android runs it with the made-up sites |
| Releases | One job builds, and another one signs after the owner approves. A draft on GitHub, and Obtainium installs it | The same two jobs, but [without approval or draft](releasing.md) |

## What is different, and why

| Obelus | Curiosa | Why |
|---|---|---|
| Material 3, with colours from the wallpaper or cover, and springy motion | Our green and pink, Alegreya Sans, Material Symbols Sharp and square corners. Material's parts get our colours and shapes in one file, `Theme.kt` | The owner wants one look on both. The numbers come from `look.rs` |
| Database, search, network and settings are in Kotlin | All of it stays in `curiosa-core`. No Room, no DataStore, no HTTP in Kotlin, except in Media3 | It exists, it is tested, and Linux uses it |
| Rust is called with short blocking functions | Also `async` functions, because most of our calls wait for a site | See "Between Kotlin and Rust" |
| One error with a text | Typed errors, with the words from the core's [Fluent files](text.md) | One was too little, says Obelus |
| Music goes on in a service, with a notification | A video goes on in a small window, without either. See "Leaving the app" | The owner chose it |
| Pictures are kept by Coil | Coil only draws and keeps them in memory. The core loads them | The core knows which hosts are allowed, and what incognito means |
| Asks for access to all files | Asks for nothing at the start | We don't read other files |
| Three levels of settings | One page, like on Linux | We have few settings. Levels can come later |
| R8 is off, and 40 of the 47 MB of its app are Kotlin and Java code that could be smaller | On from the first build | It can break UniFFI and JNA, and that is easiest to find while there is little code |
| The first password of the signing key is in the Git history | A secret and random one from the start | |

## Between Kotlin and Rust

- A new crate, `curiosa-android`, wraps `Core` for UniFFI. `curiosa-core` stays without UniFFI. Generated
  `unsafe` gets an exception in one module.
- Lists cross in pages of small rows. Changes arrive as a callback that says "read again", which Kotlin turns
  into a flow. Video never crosses.
- In UniFFI 0.33, cancelling a coroutine drops the Rust future, and our calls stop when they are dropped. Its
  manual promises no cancelling, though, so a test has to check it.
- A panic becomes an exception in Kotlin. It fails that call or that item, and never the app.
- A list is only shown once its first rows are there, or it forgets where someone was.

How it is built:

- Objects of the core stand for what is open: `VideoList`, `ShortsList`, `History` and `Watch`. Each gets a
  `Listener`, which only says that something changed. `read()` then returns the rows since the first one that
  differs, so that a long list doesn't cross again for each page.
- In Kotlin, `OpenList`, `OpenShorts`, `OpenHistory` and `OpenVideo` turn that into flows. They live as long as
  the page is open, not only while it is visible.
- All text comes from the core's [Fluent files](text.md).
- Tests of the bindings run on any computer: `CoreTest` uses the real library through JNA. It showed that
  cancelling, typed errors and panics behave as above.

What only Linux has so far, and Android will need, moves into the core first, so that nobody writes it twice.

## Plugins on the phone

Plugins run as on Linux: compiled by wasmtime, which notices some errors through signals. The compiled
plugins are kept on disk. That was decided from what the first app measured on the owner's phone, a Galaxy S25
Ultra with Android 17 (2026-12-28, [#17](https://github.com/ladysharkyshark/curiosa/issues/17)):

| | Loading a plugin | Reading PornHub's search page |
|---|---|---|
| Compiled | 44 to 94 ms | 1.0 ms |
| Compiled, from the disk | 7 to 15 ms | 0.7 ms |
| Compiled, without signals | 96 to 186 ms | 0.8 ms |
| Pulley, wasmtime's interpreter | 53 to 99 ms | 22.7 ms |

- No broken plugin crashed the app: not with a panic, an endless loop or too much memory. So wasmtime's signals
  and those of Android's runtime get along.
- If another phone doesn't allow compiling, Pulley is good enough. Nothing chooses it by itself yet.
- Measuring needed about 200 MB of memory at the end, with videos and the web view.
- The core is one library, with BoringSSL's C++ inside. Android has no C++ library for apps.

## Video

- Media3's ExoPlayer plays what the core picks, with the phone's decoder. GStreamer isn't needed.
- The core prefers AV1. A phone without a decoder for it in hardware would get hot, so the app tells the core
  which codecs are slow there (`Setup::slow_codecs`).
- The owner's phone decodes AV1, H.264, H.265 and VP9 in hardware, up to 4K. It dropped no picture of our made-up
  videos in AV1 (1080p and 4K, HLS) and H.264, and showed the first one after 64 to 141 ms.
- Streams need our headers, and an address that needs a login must not follow redirects.
  Media3's module for OkHttp allows that.
- PornHub's joined playlist is a `data:` address, which Media3 can read. In our test it stayed at 480p. Media3
  doesn't measure how fast files inside the app load, and goes up only once 10 seconds are buffered, but the
  video had 8. So whether it switches still has to be tried with a server.
- None of GStreamer's traps in [video.md](video.md) apply, but Media3 will have its own. The hardest streams are
  AV1 over HLS, and xHamster's H.264 over HLS.

### The player

- There is one video at a time, and its picture is always the same view: large above its page, small at the
  bottom, on the whole screen, or in Android's window. So it never stops when that changes.
- The core says what to play, and what to try next when that fails. ExoPlayer only gets an address. Its error
  messages aren't logged, because they can contain that address.
- Back and swiping down make the video small, and swiping further closes it. The owner chose that on 2026-12-28.
  A video that can't be loaded closes instead.

### Leaving the app

Inside the app, a video goes on in the small player at the bottom, as it does in the corner on Linux.

Outside the app, it goes on in Android's small window above other apps. The owner chose that on 2026-12-27.

- Only a video that is playing does this. A paused one stays in the app.
- The window has a button to play and pause, and nothing in it names the video.
- Closing the window or turning the screen off pauses the video and saves the position. So nothing plays
  unseen, and no service in the background is needed.
- The app lock doesn't close the window, but asks before the app opens again.

## Links from other apps

- **Android only opens links by itself in an app that the site approved**, with a file on its domain. These sites won't
  do that, so someone allows each host under "Open by default" in Android's settings. Ours have a line that
  leads there. Without `autoVerify`, Android doesn't even ask the sites.
- The filters are in the manifest, which can't change after the app is built. So they only cover sites that
  we know, and not someone's own Lewdex or plugins from repos.
- They only match videos, by host and path. What someone allows can't be split further, so links to creators
  would come with the same switch, and the owner only asked for videos.
- `Core::find` asks the plugins what is at an address, as the search field does. If none knows it, the browser
  gets it. `Context.browse` names a browser for that, because Android could open Curiosa again.
- The share menu takes any text with an address in it.
- A link waits until the app is unlocked. The activity is `singleTask`, so that a link from another app doesn't
  start a second one beside the player.

## Older versions of Android

The app runs on Android 14 and newer. At first it needed 17, only to keep things simple. The owner changed that on
2026-12-29, so that nobody is left out for no reason.

- **Why not older than 14:** downloads outside of the app are a kind of job that Android has since 14. Older
  versions would need a service instead, which is a second way to do the same.
- **What differs:** the permission for the local network only exists since 17, so the app doesn't ask for it
  before. Android 14 and 15 only use the newer way of going back because the manifest says so.
- **Tests:** CI uses the whole app on Android 14 and on the newest version. Android's lint finds calls that 14 doesn't
  have. So a feature of a newer version needs a check of the version, and something else to do without it.

## Privacy

- The list of recent apps shows no picture of the app. This is there from the first version that shows
  a video, not only at the end.
- If there is ever a notification or a lock screen control, it says "Curiosa", without a title or picture.
- Android's backup to someone's Google account leaves everything out. The library has history and logins.
- Downloads go into the app's own folder, where the gallery doesn't find them. "Save a copy" puts one
  elsewhere. Uninstalling deletes them, and the app says so.
- The app lock uses the phone's fingerprint or PIN instead of a password of its own. It asks at the start, and after
  a minute in other apps, so that choosing a file doesn't lock it. If someone removes the phone's screen lock, the
  app opens without asking. Otherwise nobody could reach their library again.
- Incognito is a switch in the settings, and has other colors. Leaving it closes the video and all lists before
  anything is kept again.
- The search field asks the keyboard not to learn from it.

## The pages

- At the bottom are Home, Shorts, Search, Subscriptions and Library, which has playlists, history and downloads.
  The owner chose that on 2026-12-28, first without Shorts, over tabs with search at the top.
- Shorts plays the visible one again and again, and the next one is a swipe away. There is only one player, so
  the small one closes when someone opens Shorts, and Shorts stops while a video covers it. Without sound, it
  leaves the music of other apps alone. "Comments and more" gives its player to the page of the short
  (`OpenVideo.handOver`), so nothing loads again there.
- Home has the tabs Recommended, Popular and New, as on Linux. Back always leads to Home, and from there out of
  the app.
- Below a video, tabs switch between related videos and comments. Comments are only loaded when someone opens
  them.

- "Recommended" starts with videos that someone didn't finish. The start page opens with the tab that it showed last.
- Holding a video plays its preview, because a phone has no mouse that can be over it.
- The settings list the sites. The page of a site also has its plugin, and "Add a site" has the other plugins and the
  repos. An update is only looked for while the app is open.

## Other parts

- **Downloads** run as one of Android's jobs for transfers that a person started. These have to start while the
  app is open, and show a notification, which doesn't name the video. Android can stop them at any time. The
  core already carries on where it was. While the app is open, they also run without the job, such as when
  someone doesn't allow notifications. A video that is downloaded plays from its file, also when its site
  doesn't answer.
- **Logins** open the site in Android's own WebView, because an app can't read another app's cookies. The
  owner chose that on 2026-12-27, over sending the login from the computer, an extension for Firefox,
  and Mozilla's GeckoView, which would make the app much larger.
  - So here someone types the password inside Curiosa, although Curiosa doesn't read it.
  - `CookieManagerCompat.getCookieInfo` in `androidx.webkit` returns the cookies with their domain, path and end,
    as `Core::log_in` needs them. Everything in the WebView is deleted before and after a login.
  - Someone says when they are logged in, by pressing a button. Asking the site after every page could look
    like an attack, and guessing from the cookies would need rules for every site.
  - The top of the page always has the host, because someone types a password there. Only HTTPS opens, and other
    apps can't take part.
  - The WebView's statistics and Google's Safe Browsing are off, because both tell Google something about it.
  - Sites with a token, such as Lewdex, don't need this.
- **Which browser we look like**: Firefox without a login, as on Linux. With one, Chrome, because the WebView is made from
  Chromium. Not Chrome on Android but on Linux, because the plugins read the pages for computers. Chrome on
  Android looks the same when someone asks for those pages. The core and the WebView get the version, the name
  and the brands from the same place, `chromium.rs`, and [sites.md](sites.md) says how it was compared.
  - If a page in the WebView loads something from `challenges.cloudflare.com`, the WebView forgets the
    visit and opens the page again as what it really is. Changing in the middle of a visit makes checks fail too. [Cloudflare's rules](https://developers.cloudflare.com/turnstile/get-started/mobile-implementation)
    ask for an unmodified browser, third-party cookies, and frames with `about:blank` and `about:srcdoc`. RedGIFs' login
    failed with "Verification failed" before that. If it fails again, the log has the number of the
    [problem](https://developers.cloudflare.com/turnstile/troubleshooting/client-side-errors/error-codes/).
- **A server at home**, such as someone's own Lewdex, needs Android's permission for the local network since
  Android 17. The app asks when someone enters such an address, and not before. Without it, connections only time
  out.
- **New videos of subscriptions** are looked for while the app is open, as on Linux. The page also looks when
  someone opens it.
- **Moving from Linux** works with the export that exists. It has no logins.

## The order

Each step ends with something that the owner can install and try.

1. **A first app that measures** ([#17](https://github.com/ladysharkyshark/curiosa/issues/17)). It has the
   real build, the bindings and our look, but one page: it runs our plugins on saved pages, plays made-up
   videos in AV1 and H.264, and shows times and memory. It contacts no site. It isn't thrown away, because
   the app grows from it.
2. **The shared logic moves into the core**, and the bindings cover what the next step needs
   ([#18](https://github.com/ladysharkyshark/curiosa/issues/18)).
3. **Browse and watch**: start page, search, creators, a video with its comments, the small player, and
   history, because the core needs it for resuming. Then the first try with the real sites, once the owner agrees.
4. **What someone keeps**: subscriptions, playlists, downloads, export and import.
5. **Sites**: settings of plugins, repos, updates and logins.
6. **The app lock, tests of updating, and the first release**
   ([#20](https://github.com/ladysharkyshark/curiosa/issues/20)).

The owner wanted logins before step 4 (2026-12-28). Steps 3 to 5 are in [#19](https://github.com/ladysharkyshark/curiosa/issues/19).

The app ID is `io.github.ladysharkyshark.curiosa`. It and the signing key can never change after the
first release. Debug builds are a separate app with their own data.

## Sources

- Obelus: [development](https://github.com/ladysharkyshark/obelus/blob/master/docs/development.md),
  [testing](https://github.com/ladysharkyshark/obelus/blob/master/docs/testing.md),
  [releasing](https://github.com/ladysharkyshark/obelus/blob/master/docs/releasing.md)
- [What changes for apps for Android 17](https://developer.android.com/about/versions/17/behavior-changes-17)
- [Transfers that a person started](https://developer.android.com/develop/background-work/background-tasks/uidt)
- [Platforms that wasmtime supports](https://docs.wasmtime.dev/stability-platform-support.html)
- [Async functions in UniFFI](https://github.com/mozilla/uniffi-rs/blob/main/docs/manual/src/futures.md)
