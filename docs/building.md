# Building and testing

## Nix

- `nix develop` has everything, also for the tests and the plugins. `nix develop .#ci` is the same
  without the tools that only people and agents need.
- `nix run` builds with [Crane](https://crane.dev), in two steps: the dependencies, then our code. After
  a change to our own code, only the second step runs. Before that, every change compiled everything.
- The first step (`buildDepsOnly app`) must not depend on anything that changes often. That is why the
  wrapper's arguments, which contain our plugins, and the patched GStreamer plugins are not in `app`.
- `NIX_OUTPATH_USED_AS_RANDOM_SEED` has to be the same in both steps. Otherwise bindgen and BoringSSL are
  compiled again.
- To check this after a change to the flake: change a source file, and run `nix build -L`. No line may
  start with `curiosa-deps>`.
- Crane is pinned to v0.24.0. Newer versions may need a newer Nix than 2.35.4.
- `nix flake update` asks api.github.com, which some cloud machines refuse with 403. There,
  `nix flake prefetch https://codeload.github.com/OWNER/REPO/tar.gz/REV` works. Then write `rev`,
  `narHash` and `lastModified` into `flake.lock` by hand.

## CI

- [ci.yml](../.github/workflows/ci.yml) runs on every push to `master`. It has seven jobs because the
  results of all don't fit on one runner's disk, and because they run side by side. Don't merge `lint` and
  `test`, or `android` and `emulator`.
- [dependencies.yml](../.github/workflows/dependencies.yml) runs `cargo deny check` every day and after each change to
  `Cargo.lock`. It looks for known security problems, licenses that aren't in `deny.toml`, and crates that were
  taken back. GitHub sends an email if it fails.
- Workflows name the exact commit of each action, because a tag can be moved to another one. To update one, change
  the commit and the version behind it everywhere.
- A new push cancels the run before it. So look at the newest run: a canceled one is not a failure.

## Tests

| | |
|---|---|
| `cargo test -p curiosa-core` | The core, with made-up sites. `tests/contract.rs` checks every plugin on saved pages |
| `cargo test -p curiosa-publish` | Makes plugin repos with `minisign` and test keys, also with the script that signs on GitHub |
| `cargo test -p curiosa-video` | Plays videos in Weston and niri, without a screen |
| `cargo test -p curiosa --test app` | Uses the app with mouse and keys in niri, with made-up sites. It checks colors in screenshots. With `-- backup`, it only tries import and export |
| `./test-asan.sh` | The video tests with AddressSanitizer |
| `crates/curiosa/live-test.sh` | The app with the real sites, without a window or sound. See [sites.md](sites.md) |

- The tests without a screen have to draw on the CPU, because Weston can't use buffers of a real GPU
  there. A machine with a GPU can therefore behave differently from CI. After changes to the test
  setup, run them on both.
- Clean logs don't prove that the picture is right. Once the video was next to its window while all logs
  looked fine. Changes to what is visible need a check of a screenshot, or a person who looks.
- Zero-copy and hardware decoding can only be tested on a computer with a GPU.

- `target` can grow to almost 50 GB. If the disk is full, the linker crashes without saying why.
- Don't run `nix build` beside the app's test on a small computer. The test then waits too long and fails.

## Screenshots

The pictures in the README are in `docs/screenshots`. Take them again after changes to what they show:

- Linux: `cargo run -p curiosa --example screenshots`. It needs no screen, and shows made-up sites.
- Android: `android/test.sh`, and then copy from `android/app/build/screenshots`: `small`, `video` and
  `next-short` are `android-home`, `android-video` and `android-shorts`, as JPEG files.

Never use real sites for them. The flowers come from
[`curiosa-made-up`](../crates/curiosa-made-up/README.md).

## Android

The app is in `android`. Its tools come from the flake, so nothing has to be installed, not even Android
Studio. The first time downloads several GB.

| | |
|---|---|
| `android/build.sh :app:installTrial` | Builds the app and puts it on the phone that is connected through `adb` |
| `android/build.sh :app:assembleTrial` | Only builds it: `android/app/build/outputs/apk/trial/app-trial.apk` |
| `android/build.sh :app:lintRelease` | Android's own checks |
| `android/build.sh :app:testSampleUnitTest` | Tests the core behind its Kotlin side, without Android |
| `android/test.sh` | Uses the app in an emulator without a window. It needs `/dev/kvm` |
| `android/test.sh --oldest` | The same on Android 14, the oldest one that the app runs on. CI does both |
| `android/test.sh --update` | Like `android/test.sh`, and whether an update from the last release keeps what someone has |
| `./android.sh build -p curiosa-android --release` | Only the Rust side, inside `nix develop .#android` |

- `trial` is as small and fast as `release`, but signed with a key that isn't secret. It is a separate app
  on the phone, so it never touches the data of a release. There is no debug build.
- Gradle calls Cargo for the core and the plugins, UniFFI for the Kotlin side of
  `crates/curiosa-android`, and `android/videos.sh`, which makes test videos with FFmpeg.
- The versions of Android's tools are in `flake.nix` and in `android/app/build.gradle.kts`. They have to be
  the same.
- Phones only get `arm64-v8a`. The emulator on a PC needs `-Pabi=x86_64`, which `test.sh` sets.
  To build that without the tests, use `nix develop .#emulator --command ./android/build.sh`.
- The oldest version of Android is in `android/app/build.gradle.kts` and `android/test/build.gradle.kts` (`minSdk`),
  in `android.sh` (`api`), and in `flake.nix` and `android/test.sh` for the emulator.
- After changing the NDK, delete `target/aarch64-linux-android` and `target/x86_64-linux-android`.
  Otherwise BoringSSL's old build stays.
- Code of the core that is only used on Linux needs a `cfg`, or this build fails with a warning about dead
  code.
- `sample` is the same app with made-up sites, Alpha and Beta, and contacts nobody. The tests use it. A search
  there for "panic", "blocked" or "robots" shows what the app does then. The site "Test", which is off at first,
  is a real plugin with mistakes to search for: "panic", "loop" and "memory".
- One case alone: `android/test.sh '-Pandroid.testInstrumentationRunnerArguments.class=…AppTest#name'`, with the whole
  name of the class. All worktrees share one emulator, so only one can test at a time.
- If Maven Central answers 429, try again later. For a while, a mirror such as
  `https://maven-central.storage-download.googleapis.com/maven2/` in `~/.gradle/init.d` helps too. Don't commit that.
- `test.sh` leaves pictures of all pages in `android/app/build/screenshots`. Look at them after changes, because
  a test can't tell whether a page looks right.
