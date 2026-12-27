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

- [ci.yml](../.github/workflows/ci.yml) runs on every push to `master`. It has five jobs because the
  results of all don't fit on one runner's disk. Don't merge `lint` and `test`.
- A new push cancels the run before it. So look at the newest run: a cancelled one is not a failure.

## Tests

| | |
|---|---|
| `cargo test -p curiosa-core` | The core, with made-up sites. `tests/contract.rs` checks every plugin on saved pages |
| `cargo test -p curiosa-publish` | Makes plugin repos with `minisign` and test keys |
| `cargo test -p curiosa-video` | Plays videos in Weston and niri, without a screen |
| `cargo test -p curiosa --test app` | Uses the app with mouse and keys in niri, with made-up sites. It checks colours in screenshots |
| `./test-asan.sh` | The video tests with AddressSanitizer |
| `crates/curiosa/live-test.sh` | The app with the real sites, without a window or sound. See [sites.md](sites.md) |

- The tests without a screen have to draw on the CPU, because Weston can't use buffers of a real GPU
  there. A machine with a GPU can therefore behave differently from CI. After changes to the test
  setup, run them on both.
- Clean logs don't prove that the picture is right. Once the video was next to its window while all logs
  looked fine. Changes to what is visible need a check of a screenshot, or a person who looks.
- Zero-copy and hardware decoding can only be tested on a computer with a GPU.

## Android

`android.sh` builds the core. It needs Rust's target `aarch64-linux-android` and the NDK:

```sh
rustup target add aarch64-linux-android
# https://dl.google.com/android/repository/android-ndk-r30-linux.zip
export ANDROID_NDK_HOME=/path/to/android-ndk-r30 RUSTFLAGS=-Dwarnings CARGO_TARGET_DIR=target/android
./android.sh build -p curiosa-core --example check --locked
```

Clear that target folder after changing the NDK. Otherwise BoringSSL is built for the wrong processor.
Code that is only used on Linux needs a `cfg`, or this build fails with a warning about dead code.
