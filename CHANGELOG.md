# What is new

For people who use Curiosa. Each version's part becomes the text of its release on GitHub.
How to write here and when to release is in [docs/releasing.md](docs/releasing.md).

## 0.7.0

- Linux: some desktops, such as niri, show HD videos in slightly wrong colors. Curiosa corrects them now, if your graphics
  card can do that. It uses a little more power, so it pauses in power saving mode. You can also let it pause on battery,
  or turn it off, below "Playback and keys" in the settings.
- Linux: some desktops that can show these colors themselves, such as sway with Vulkan, got them wrong for videos that don't
  say which colors they use. That is fixed.
- Linux: the Flatpak gets new versions with `flatpak update`. If you have an older one, you have to
  [switch over once](https://github.com/ladysharkyshark/curiosa/blob/master/docs/flatpak.md#updates). Your library and
  logins stay.

## 0.6.0

- The first time Curiosa opens, it says that it is for adults, and shows the sites that it uses, so that you can turn
  some off. Nothing is loaded from them before you go on. If you already use Curiosa, you won't see this page.
- The settings have a page "About" with the version, the source code, where to report problems, and the licenses.

## 0.5.2

- Linux: the settings list the free software, fonts and icons inside the app, with their licenses. They are below
  "Privacy and backup".
- Linux: the Tab key also reaches the buttons for export, import, deletion, and the folder of the downloads.

## 0.5.1

- The settings say which version of Curiosa you have: at their end on Android, and below "Privacy and backup" on Linux.
- The settings no longer say that RedGIFs is searched. Its videos are only in Shorts.
- Android: "Open links to videos" says what to do on the page that it opens.
- Linux: the Flatpak reads video files with GStreamer 1.28.10, which has many security fixes.
- Plugins can't get around the limit for their memory any more.

## 0.5.0

- PornHub: an interrupted download starts from zero even less often, because the app asks the site more patiently for
  the parts that fit.
- Android: links to videos on PornHub, RedGIFs, xHamster and XVideos can open in Curiosa. Android wants you to allow each
  site first: "Open links to videos" in the settings leads there. All other links stay in your browser.
- Android: Curiosa is in the share menu of other apps, and opens links to videos, creators and niches from there.
- Android: if the phone has no screen lock, "Lock Curiosa" always says so where you can see it.

## 0.4.0

- Android: Curiosa now runs on Android 14 and newer. Before, it needed Android 17.

## 0.3.3

- Linux: a downloaded video no longer stays at "Loading…" now and then, which happened when the computer was busy.
- Linux: a video no longer stops at once if you start it again just when it ends.
- xHamster: favorites that are shorts aren't missing anymore, and links to shorts open.
- PornHub: looking for new videos of models takes half as many requests.
- PornHub: the pages of ordinary users show their videos.
- A download waits when there is no connection, says so, and continues by itself. Before, it gave up after some
  minutes.
- A download that was interrupted doesn't start from zero just because the site offers other parts of the video
  the next time.

## 0.3.2

- Linux: export, import and choosing a download folder open their dialogs if you start Curiosa with Nix. Before,
  nothing could happen when you pressed the button.
- An import keeps the check mark of a video that you watched to the end on the other device, and doesn't change what
  you marked as AI on this one.

## 0.3.1

- Android: the words and buttons over a short are smaller, and fade out after 3 seconds. A tap brings them back, and
  the next one pauses. The options are behind one button, and a tap on the title opens the comments and more.
- Android: the line of a short is thin until you touch it.
- Android: a short with PornHub's intro starts again without a wait.
- Without an internet connection, or when a site can't be reached, the app says so in plain words. The technical
  details are only in the log now.

## 0.3.0

- PornHub's intro is skipped, in Shorts and in other videos. A video that starts without it is played from its
  beginning.

## 0.2.2

- Android: you can go to another place in a short with the line at its bottom. Before, that opened its page.
- The page of a short goes on from where the short was. On Android it doesn't load the video again.

## 0.2.1

- Android: the browser for logging in no longer pretends to be on a computer when a site checks whether you are
  human. RedGIFs' login should work with that.
- The Flatpak says which version it is, such as in `flatpak list`.

## 0.2.0

- On Linux, you can now install Curiosa as a Flatpak, without Nix. Download the `.flatpak` file below. It starts with
  an empty library: export yours from the other version and import it.

## 0.1.1

- Creators that you follow on RedGIFs are no longer in your subscriptions, because they can be thousands. Shorts still
  has videos of them.
- Shorts has more of the niches that you follow, if you also follow many creators.
- Unfollowing a creator now reaches RedGIFs if you follow more than 2,000 there.

## 0.1.0

The first release. The Android app needs Android 17 and a 64-bit ARM phone. On Linux, start it with
[Nix](https://nixos.org): `nix run github:ladysharkyshark/curiosa/v0.1.0`.

- Browse and search PornHub, xHamster and XVideos in one place, and your own Lewdex server.
- Shorts from PornHub and RedGIFs, with niches to follow.
- History, subscriptions, playlists and downloads stay on your device. Export them on one and import them on another.
- Log in to PornHub, xHamster, RedGIFs and Lewdex to use your favorites and subscriptions there, and to tell them what you watch and like if you want that.
- Hide videos that were made with AI.
- An app lock.
- Add more sites from plugin repos.
