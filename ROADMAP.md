# Curiosa roadmap

A native app that browses, plays and downloads porn from several sites in one place.
Linux first, then Android. No servers of our own. Sites are added by plugins.

This is the plan and what was found out on the way. What is left to do is in the
[issues](https://github.com/ladysharkyshark/curiosa/issues), sorted by
[milestone](https://github.com/ladysharkyshark/curiosa/milestones). [AGENTS.md](AGENTS.md) says how to
work on them.

| Step | State on 2026-12-29 |
|---|---|
| 1. Zero-copy video | Done. HDR to SDR conversion is an issue for later |
| 2. Reach both sites | Done |
| 3. Plugins | Done |
| 4. The Linux app | Built and [released](docs/releasing.md). Trying [all of it](https://github.com/ladysharkyshark/curiosa/issues/6) on a real desktop is left |
| 5. Downloads | Done |
| 6. Plugin repos and accounts | Done. [Plugin repos](docs/plugin-repos.md) have one of our own. A login for XVideos is [missing](https://github.com/ladysharkyshark/curiosa/issues/48) |
| 7. Android | [Done](docs/android.md). It can do what the Linux app can, and is [released](docs/releasing.md) |

## Decisions

| Topic | Choice |
|---|---|
| Linux UI | Iced (Wayland first) |
| Video on Linux | GStreamer, zero-copy, in its own crate |
| Look | The same on Linux and Android: Alegreya Sans and Material Symbols Sharp, colors in `look.rs`, square corners |
| Text of the apps | Fluent files in the core, made into Rust functions by `fluent-typed`. American English only, for now. See [docs/text.md](docs/text.md) |
| Android | Kotlin, Compose and Media3 over the Rust core, made like Obelus. See [docs/android.md](docs/android.md) |
| Plugins | WebAssembly components with a WIT interface, run by wasmtime |
| HTTP | In the core, imitating a browser with `wreq`. Plugins never open connections |
| Plugin repos | Git repos with an index and signed `.wasm` files, read over HTTPS. See [docs/plugin-repos.md](docs/plugin-repos.md) |
| First sites | PornHub and xHamster, then Lewdex, a library of someone's own videos on their own server, and XVideos |
| Accounts | Optional, by importing cookies from a browser or with a token. They can let a site know what they watch and like, and whom they follow |
| Checks such as Cloudflare's | You pass them in your own browser, and the core reuses its clearance cookie. No web view in the Linux app, no automatic solving |
| Telemetry | None of ours. Reporting views to a site is off by default |
| License | Apache-2.0 |

## Crates

| Crate | Job | Must not know about |
|---|---|---|
| `curiosa-video` | Iced widget and player on GStreamer | Sites, plugins, our app |
| `curiosa-plugin` | The WIT files and a small SDK for plugin authors | The app |
| `curiosa-core` | HTTP, plugin host, downloads, repos, and the database with everything on top of it: search, history, subscriptions, playlists | Iced, GStreamer, any media library |
| `curiosa` | The Linux app | |
| `curiosa-android` | What the Android app in `android` gets from the core, through UniFFI | Compose, anything else of Android |
| `uniffi-bindgen` | Only a tool: generates the Kotlin side of it | |
| `curiosa-made-up` | Pictures and words of videos that don't exist, for screenshots and tests | |
| `curiosa-publish` | A command that signs plugins and puts them into a plugin repo | The app |
| `plugins/*` | One per site, compiled to WASM | Everything but `curiosa-plugin` |

Below, `video`, `plugin-api`, `core` and `app` are short for these.

## The core's API

Android will call the same core, so it is shaped for that from the start:

- Lists come in pages of small rows, never whole libraries.
- Only networking is async, and every long call can be canceled by an explicit call of ours.
- Errors are typed. One bad video, page or plugin gives an error for that item, never a crash. Panics
  are caught per item as a last resort, so release builds must unwind.
- Players stay separate per platform. Shared decisions, such as which quality to pick, are in the core.
- `Core` is the only thing an app needs. It has the sites, and the `Library` with everything that is
  kept on the device. An app only draws what these return, and says what someone did.
- Plugins are exchanged while the app runs. So `Core::sites` returns a new list each time, and
  `Core::plugin_changes` says when to ask again.
- Incognito is a switch in the library, which then refuses to add anything. An app can't forget it.
- Database calls block for some milliseconds, and deleted data is overwritten in the file.
- The library keeps the pictures of its videos, because the addresses of PornHub's expire.
- It also keeps what plugins return for lists, creators and comments, so that the sites get fewer
  requests (`answers.rs`):
  - A search and a creator's videos are good for an hour, the start page for 30 minutes, favorites and
    comments for 10 minutes, and what a site says about a creator for a day. All pages of a list get old
    together. `Core::ask_again` ends that earlier.
  - Streams are never kept, because their addresses expire and contain the visitor's IP address. Playing
    a video always asks the site, and so does the check for new videos of subscriptions.
  - Errors and empty pages are not kept, and nothing is read or kept while incognito.
  - Logging in or out, or removing a plugin, deletes everything of the site. A plugin whose file changed
    is asked again. Deleting the history deletes all of it.
  - It is at most 20 MB, and the oldest goes first.
- `Feed` mixes the sites (`feed.rs`). Each gets places in regular distances, by the size of its library and
  the setting `shares`. Videos without a place wait, and a site is only asked for its next page when they
  soon run out. What someone has seen never moves.
- A plugin says how many videos its site has with `library-size`. For the large sites it is a rough
  fixed number, because only the number of digits matters much. Lewdex counts, which is one more request a
  day to someone's own server.
- Videos that were made with AI are hidden in the core (`library/ai.rs`), so that all apps do the same. A
  `Feed` and the library's own lists leave them out and count them. The app only asks `Library::hides`
  for what isn't in a list. The answers of sites are kept with them, so the setting works at once.
- `Shorts` is a `Feed` of short videos, and knows which one is visible (`shorts.rs`). It loads the streams of that
  one and then of the next, never two at once, and nothing ahead on a site that failed. Streams that came with the
  list are only kept in memory, for 10 minutes. A plugin can keep a short text there too, such as a token
  (`remember` and `recall`).
- A plugin can say what intro its site puts in front of videos, with how it sounds. `intro.rs` decodes the start of
  the smallest HLS stream and compares, before `Core` returns the streams. `Playback` then starts behind it. If
  that takes longer than 2 seconds, or 5 for a short, or anything is unclear, nothing is skipped.
- For a site with the features `niches` or `creator-shorts`, `shorts/mix.rs` puts together what someone follows there
  and what the site picks. It asks for at most two niches and two creators per page, in turns. `NicheList` in `niches.rs`
  is for finding niches, and `library/niches.rs` keeps the followed ones.
- A site with the feature `ai-videos` has a list of them, which `checks.rs` reads once a day, because the
  site's other lists don't say which ones they are. At most 10 pages, with 10 seconds between them.

## Tests

Set up with the first crate. CI runs everything except the live tests, and nothing is merged or
released while it fails.

| What could change | What catches it |
|---|---|
| The public API of `video` and `plugin-api` | `cargo-semver-checks`, against the last release |
| The plugin interface | Already-compiled plugins from every supported version are kept, and must still load and run |
| The core's behavior | One contract test suite that every plugin has to pass |
| Our parsing of a site | Tests on saved pages, with personal data removed |
| The site itself | Live tests: search, open a video, resolve a stream. They have to pass before a release |
| Android support in the core | CI builds `core` for Android from its first week |
| Iced, GStreamer or wasmtime | Versions are locked, and updates go through the same tests |

The parsers of untrusted data in the core (repo indexes, HLS playlists) should be
fuzzed. Nothing is yet.

Live tests don't block every push, because a site can be down or refuse CI servers. They run on a
home connection. Every fixed bug gets a test that fails without the fix.

## Unsafe code

- Only `video` may have handwritten `unsafe`. `core` and `app` deny it. Code generated for the plugin
  interface and UniFFI contains some, so it gets a narrow exception in a module of its own.
- Each block has a `SAFETY` comment that says what must hold and what guarantees it. Clippy's
  `undocumented_unsafe_blocks` and rustc's `unsafe_op_in_unsafe_fn` are errors.
- The module's docs list its invariants, each with the name of its test or the reason it has none.
  Examples: the window outlives our surface, the surface outlives the pipeline's use of it, and
  everything is destroyed in that order.
- Types enforce invariants where they can, with tests that misuse doesn't compile.
- The rest is tested in a headless compositor: creating, resizing and closing in every order,
  repeatedly, with AddressSanitizer on. Miri can't run the calls into C, so it only covers plain Rust.
- Tests can't prove zero-copy without a real GPU, so that check runs on the laptop before a release.

## 1. Zero-copy video (hardest, so first)

The `video` crate and a tiny demo app that plays a file or URL.

How it works: the decoder leaves frames in GPU memory (DMA-BUF). GStreamer's `waylandsink` hands
them to the compositor on a Wayland surface that we place beneath the Iced window. The window is
transparent where the video goes, so Iced draws the controls on top.

1. Play a file with hardware decoding and `waylandsink`, in GStreamer's own window.
2. Get the window's Wayland handles from Iced (`window::run`), and create our surface beneath it.
3. Give that surface to `waylandsink`, with the controls drawn above the video.
4. Keep it aligned while resizing, scrolling, going fullscreen and changing display scale.
5. Put it behind a safe API: load, play, pause, seek, volume, speed, quality, position, errors.

Done when:
- 1080p and 4K H.264, and AV1, play on the Framework 16 with controls on top. HDR and subtitles are
  tried too, and what doesn't work is written down.
- GStreamer negotiates `memory:DMABuf`, and the Wayland log shows no shared-memory video frames.
- Resizing and closing the window never crash or leave a stray surface.
- All `unsafe` is in one small module and follows the rules under "Unsafe code".
- The tests above run in CI, including a playback test in a headless compositor.

Risks:
- The video may lag behind the window while resizing or scrolling.
- The video is a plain rectangle: no rounded corners or fades, and nothing inside Iced can be under it.
- The compositor may not accept the decoder's format, which would add a GPU conversion.

If GStreamer fails on the files that matter, we compare it with libmpv before going further.

Fallback: copy NV12 frames through RAM into an Iced shader. It is also the likely choice for hover
previews and X11, but is only built if we need it.

## 2. Reach both sites

Small and throwaway, but it could change the plan. Can run alongside step 1.

- Fetch a search page and a video page from each site with `wreq`.
- Find out whether PornHub's JS challenge still appears, and save one if so.
- Resolve a stream, and find out whether the video servers accept GStreamer's own HTTP client.

Done when: one video from each site plays in the step 1 demo.

If the video servers want a browser too, the core downloads the data and feeds the player.

Found on 2026-12-26, with one or two videos per site, by a test program that the
plugins have replaced since:

| | PornHub | xHamster |
|---|---|---|
| Pages with `wreq` | Work, no JS challenge | Work |
| Streams | HLS and MP4, H.264 up to 1080p | HLS in AV1 and H.264 up to 4K, MP4 in H.264 up to 720p |
| GStreamer's own HTTP client | Works if it sends a `Referer`, otherwise 410 or 412 | Works without extra headers |
| Where the addresses are | JSON in the page. MP4 files are in a second JSON file | JSON in the page, but scrambled |

- So GStreamer can fetch the videos itself, and the core does not have to feed the player. A stream
  needs headers next to its address, in the plugin interface too.
- Automatic quality works on xHamster, where one HLS playlist lists every quality. PornHub has a
  separate one for each, so the core joins them into one playlist (`adaptive.rs`). It works with the
  real site since 2026-12-26.
- Seeking in PornHub's MP4 files worked, although its servers ignore ranges for some files at first.
- xHamster changes how it scrambles addresses now and then. The constants come from yt-dlp, and the
  plugin will need updates like yt-dlp does.
- From some places, PornHub only shows a safe-for-work catalogue, and xHamster wants to verify the
  visitor's age. The app has to recognize both and say so, instead of showing no results.
- GStreamer 1.28.9 loses key frames of xHamster's H.264 in HLS, with every decoder. The site ends
  segments with empty packets, which `tsdemux` doesn't count, so it believes that data is missing.
  GStreamer's main branch ignores that in HLS (`ignore-continuity-counter`, for 1.30), and until then
  our flake has a backport of it.
- Opening an HLS video aborts the whole app now and then, because of a race in GStreamer's HLS element.
  Until merge request 13604 is in a release, `nix/hls-start-race.patch` has the same fix.

## 3. Plugins

- Write the WIT interface: search, home, video details, streams, creators, comments.
- Build the host: allowed domains, time and memory limits, no files or sockets.
- Write both plugins, with the plugin and site tests described under "Tests".

Done when: both sites work through the same interface, with no site-specific code in `core`.

How it is built:

- A plugin describes itself with a function, so there is no separate manifest to keep in step. The
  repos of step 6 don't have one either.
- One call gets a video's details and streams, because both sites have them on the same page.
- xHamster shows unrelated videos when a search finds nothing, and nothing on the page says so.
- Every call runs in a new instance without cookies, so that a plugin can't leak or mix up anything
  between calls. Only someone's login (step 6) comes along, and the plugin doesn't see it.
- Search covers every section of a site at once, and the app doesn't show that they exist.
- The interface has no stability promise until someone else wants to publish a plugin. Until then no
  old compiled plugins are kept for tests.
- `cargo run -p curiosa-core --example check -- FOLDER` tries the plugins on the real sites. It
  prints no titles, names or addresses.
- Plugins log with the usual macros of the crate `log`. The core logs every call and request itself. At
  no level does the log have titles, names or whole addresses, and a test checks that.
- A plugin can have settings: a struct with `#[derive(Settings)]`, whose fields are switches, numbers,
  texts, choices or a server. The app builds the page from it. The core checks what someone enters, so
  a plugin only gets values of the right kind and size, through `settings()`.
- A plugin whose site runs on many servers has a setting of the type `Server`. Someone types the address,
  only HTTPS is accepted, and the core lets the plugin connect there besides its own hosts. The plugin
  can't choose the address itself. Another address logs out, so that no server gets the login of another.
- Every plugin in `plugins` has to pass `crates/curiosa-core/tests/contract.rs`, with saved pages that
  its `tests/site.json` lists.
- The addresses of MP4 files on both sites contain the visitor's IP address. Never log or share them.

## 4. The Linux app

- Combined home and search, video page, creators, comments.
- Player: automatic quality that follows the connection, or a fixed one. Speed, keyboard shortcuts,
  resume where you left off.
- Local subscriptions, history, playlists, and import and export.
- Incognito mode and an app lock.

Done when: it can replace the two websites for everyday watching, without an account.

Since 2026-12-26 the app has its design, and pages for everything above. What the sites' searches
can't filter is said above the results. The app lock only hides the app: it encrypts nothing. Nobody has gone
through all of it on a real desktop with the real sites yet
([#6](https://github.com/ladysharkyshark/curiosa/issues/6)).

## 5. Downloads

- MP4 and HLS, joined without re-encoding, with a queue, resume and renewed links.
- Title, performers, tags and source URL written into the file.

- Done in the core and the app since 2026-12-26. One short video of each real site worked up to 1080p
  (PornHub) and 2160p (xHamster, AV1 over HLS). On 2026-12-29, videos of 30 minutes
  finished on both sites, as a file and over HLS: after a restart at 40 %, and after losing the network for 1 and 6
  minutes. Over HLS, they also finished after their address had expired. All of them played and seeked in mpv.
- The app plays the finished file instead of the site's streams, also without network.
- `transmux` makes one ordinary MP4 file out of the parts of HLS, with separate sound if there is some,
  and `mp4ameta` writes the tags. Every picture stays the same. Encrypted HLS doesn't work.
- Files that aren't MP4, such as Matroska or AVI, stay exactly as they are, with the ending that fits.
  Tags are only written into MP4.
- Each try asks the site for the video again, so expired addresses don't matter. Unfinished files are
  hidden, next to where the finished one will be.
- Without a network, a download waits as long as that takes. If only the site can't be reached, it gives up
  after an hour, so that others get their turn. If the site doesn't offer what is partly there, it is asked ten
  more times before the download starts from zero.
- `cargo run -p curiosa-core --example download -- PLUGINS FOLDER [HEIGHT]` downloads a video from every
  site. It prints no titles or addresses. It can also take a long one, stop in the middle and carry on.

Done when: an interrupted download finishes after a restart, and the file plays and seeks elsewhere.

## 6. Plugin repos and accounts

- Add and remove repos, with a default one. Install, update and roll back plugins.
- Signatures: the author's key is pinned on first install.
- How both work is in [docs/plugin-repos.md](docs/plugin-repos.md). The core does all of it, and
  the settings show it, under "Sites".
- Cookie import, then subscriptions, favorites and premium videos from the account.

How accounts work (`accounts.rs`, `browsers.rs`), since 2026-12-26:

- Someone logs in with their browser. The app copies the site's cookies from it, asks the plugin who
  that is, and keeps them if the site knows. `cookie-scoop` reads them. It leaves out cookies that
  belong to a container or a partition. On Android, a web view has to deliver them.
- A site with a login gets it with every request to `site-hosts`, but not while incognito. Pictures and
  streams don't get it, because they come from other hosts, unless the plugin has `media-login`. Even
  then, no other host gets it. The player sends it with `media_authorization`, and follows no redirects
  then.
- Instead of cookies, a site can use a token that someone makes there and pastes into the app. A plugin
  asks for that with `token-page`, the address where tokens are made. The plugin doesn't see the token.
- Every site has a page in the settings, with the plugin's settings, the login and the plugin's version.
- If a plugin can report what is watched, what is liked or who is followed, that page has a switch for each. All
  are off at first, and nothing is sent while incognito. `sends.rs` does it, one after another.
  - `report-watched` gets the position every 15 seconds, for sites that remember it, such as Lewdex.
    `report-view` is called once, after 10 seconds of playing, for sites that count views, such as PornHub.
  - Reporting a view can need something from the page of the video, such as a signed address. The plugin returns
    it as `view-ticket` with the video, and gets it back. The core only keeps it in memory.
  - A plugin finds out first how it is on the site, because the same button can like a video and take that back.
- When a site replaces a cookie of the login, the library keeps the new one. The library isn't
  encrypted, and the export leaves logins out.
- The client looks like Firefox or Chromium, whichever the login came from, and like Firefox without one.
- A plugin doesn't see the login. It can name single cookies that it needs, for sites whose requests
  repeat one of them.
- With `needs-account`, a site is left out until someone logs in. This is for sites like OnlyFans.
  Such a plugin will need more: a token from the browser's local storage, exactly the browser's user
  agent, and rules for signing requests that change often. Videos with DRM won't play.
- Both plugins have the account, favorites and who someone follows. A plugin can send a request
  without the login. xHamster needs this: with a login, it redirects to the section that the account
  uses, and the others would be missing. So only its recommendations use the account, and the plugin
  switches through the sections for them.
- PornHub answered 403 to everything after about 80 creators had been checked, 4 at a time. Probably it
  counts requests, but that isn't proven. So `checks.rs` asks each site for one creator in 10 seconds,
  after what someone opens by hand. After a refusal it leaves the site alone for an hour, and twice as
  long each time, up to a day. The library remembers that.
- That wasn't enough. Since 2026-12-27, one page has the new videos of everyone someone follows on
  PornHub, and the client copies the current Firefox. What is known is in [docs/sites.md](docs/sites.md).
- If someone wants that, `sends.rs` tells the site how far they watched, every 15 seconds and when the
  video stops. The page of a video has a button to like it then. Not while incognito, and progress not
  while the history is paused.
- Not known yet: how PornHub and xHamster mark a paid account, and how xHamster splits up a long list of
  followed channels.
- `cargo run -p curiosa-core --example outline -- HOST /path` shows how a page looks to someone who is
  logged in, without texts and names. The example `login` tries everything that needs a login.

Done when: a third-party plugin installs from a git URL, and a bad signature is refused.

**This is version 1.**

## 7. Android

Made like Obelus, with our look. [docs/android.md](docs/android.md) has what we took from
Obelus, what is different, and the order. The owner's phone runs the plugins compiled, as Linux does. Browsing and watching came first.

Done when: it can replace the Linux app on the phone, and updates keep the library.

## Checks for humans, when a site needs it

Planned on 2026-12-26, nothing is built. PornHub and xHamster had no Cloudflare checks in our tests, but
another IP address or a change at a site can bring them. This has to work before the first plugin that
needs it.

Without a site that has checks, and tested with a made-up one:

- The core recognizes the header `cf-mitigated: challenge`, so plugins need no code for Cloudflare. The
  error has the address to open. Plugins can return the same error for other companies' checks.
- The app shows one message per site, with a button that opens the browser. It never opens it by itself.
- Downloads pause until the check is passed. Now a check makes them fail. Background work never asks.
- Fewer checks: keep Cloudflare's cookies between calls, imitate a current browser on the right system
  (done), keep pages for some minutes, and stop asking a site that checks.

With any website that has a check, on the laptop:

- Test whether a site accepts `cf_clearance` from the core. It lasts 30 minutes by default, and is said to
  be tied to the IP address, the user agent and the TLS fingerprint, so the core has to imitate the
  browser that got it.
- If it works: read the cookie from the browser, and keep it apart from accounts, in a table of its own.
  `cookie-scoop` 0.3.0 skips it, because it is partitioned. Plugins never see it.
- If it doesn't: a browser extension that sends the core's requests.

Android can't read another browser's cookies, so the check opens in a WebView in the app there.

GStreamer's HTTP client can't imitate a browser. If a site also checks on its video servers, the core has
to download the video and feed the player.

## Not planned

Getting around region blocks or age checks, commenting, a CLI, and any hosted service.
