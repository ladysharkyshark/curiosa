# Curiosa

An app for Linux and Android that browses, plays, and downloads porn from several sites in one place. It's free
software, with no ads, no tracking, and no servers of its own.

![The start page, with popular videos from two sites](docs/screenshots/home.jpg)

<sup>Real videos don't belong in a public repository. So the sites in these pictures are made up, and everyone
in them is a flower.</sup>

## What it does

- **Every site at once.** One search asks all of them. The start page has what they recommend, what is popular,
  and what is new.
- **Your library stays with you.** History, subscriptions, playlists, and downloads are kept on your device, and
  work the same for every site. History, subscriptions, and playlists can be exported to another device.
- **A real player.** No browser and no web page. On Linux, video stays on the graphics card all the way to the
  screen. It goes on in the corner while you look for the next one.
- **Shorts**, from several sites in one feed, and from the niches that you follow.
- **Your accounts, if you want.** Browsing and watching work without one. Log in to see your favorites and who you
  follow. Telling a site what you watch, like, or follow is off until you turn it on.
- **Private.** It can lock itself, go incognito, and hide videos that were made with AI.
- **More sites through plugins.** They run in a sandbox, and can only reach the addresses that Curiosa shows
  you before you install them.

| | |
|---|---|
| ![A video with its comments](docs/screenshots/video.jpg) | ![Search results, while a video plays in the corner](docs/screenshots/search.jpg) |

The Android app can do the same:

| | | |
|---|---|---|
| ![The start page on a phone, with a video that goes on below it](docs/screenshots/android-home.jpg) | ![A video on a phone](docs/screenshots/android-video.jpg) | ![A short on a phone](docs/screenshots/android-shorts.jpg) |

## Sites

| | Search | Shorts | Login |
|---|---|---|---|
| PornHub | Yes | Yes | Yes |
| xHamster | Yes | | Yes |
| XVideos | Yes | | [Not yet](https://github.com/ladysharkyshark/curiosa/issues/48) |
| RedGIFs | | Yes | Yes |
| Lewdex, for videos on your own server | Yes | | Needed |

Someone else's plugin can add another one. [How that works](docs/using.md#more-sites).

## Install

For adults only. Curiosa is young, and some things haven't been tried much. If something doesn't work, please
[open an issue](https://github.com/ladysharkyshark/curiosa/issues/new), and add
[the log](docs/using.md#when-something-doesnt-work) if you can. If it puts people at risk,
[report it privately](SECURITY.md) instead.

**Android:** you need Android 14 or newer and a 64-bit ARM phone. Download the APK from the
[latest release](https://github.com/ladysharkyshark/curiosa/releases/latest). To get updates by themselves, add
`https://github.com/ladysharkyshark/curiosa` to [Obtainium](https://obtainium.imranr.dev) instead.

**Linux:** you need a 64-bit PC (x86-64) with Wayland, and [Flatpak](https://flatpak.org/setup/):

```sh
flatpak install --user https://ladysharkyshark.github.io/curiosa/curiosa.flatpakref
```

The first time, Flatpak also downloads up to 1 GB from Flathub, if other apps haven't brought it already. New versions
come with `flatpak update`. If you have 0.6.0 or older, [switch over once](docs/flatpak.md#updates); your library and
logins stay. Curiosa can copy logins from Firefox, LibreWolf, Zen, and Floorp, but not from browsers like Chromium.

With [Nix](https://nixos.org/download/) and [flakes](https://wiki.nixos.org/wiki/Flakes), this downloads, builds,
and starts it instead, which takes a while the first time:

```sh
nix run github:ladysharkyshark/curiosa
```

PornHub, xHamster, XVideos and RedGIFs work at once. [Using Curiosa](docs/using.md) has the first steps, the keys, how
to log in and add sites, and what to do when something doesn't work.

## Contributing

What is left to do is in [the issues](https://github.com/ladysharkyshark/curiosa/issues), and
[the roadmap](ROADMAP.md) explains the plan and how everything is built. [AGENTS.md](AGENTS.md) says how to take
an issue and what to check before a push. It is for people too.

```sh
nix develop
cargo build --profile plugin --target wasm32-unknown-unknown -p plugin-lewdex -p plugin-pornhub \
  -p plugin-redgifs -p plugin-xhamster -p plugin-xvideos
CURIOSA_PLUGINS=target/wasm32-unknown-unknown/plugin cargo run --release -p curiosa
```

`nix run .#publish -- FOLDER` signs the plugins and puts them into a [plugin repo](docs/plugin-repos.md).

The video player also has a small demo of its own:

```sh
cargo run --release -p curiosa-video --example player -- video.mp4  # or a URL
```

[The player's own README](crates/curiosa-video/README.md) explains how to use it in another app.

It prints where the decoded frames are. `DmaBuf` means that they stay on the GPU.

### Tests

```sh
cargo test      # opens its windows in a compositor without a screen
./test-asan.sh  # the same, but also finds memory that is used after it was freed
```

## License

[Apache 2.0](LICENSE). The flowers are photos of the Smithsonian Gardens, under CC0.
[Which ones](crates/curiosa-made-up/README.md).
