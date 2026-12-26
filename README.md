# Curiosa

An app for Linux that browses, plays and downloads porn from several sites in one place. Early days:
so far it searches PornHub and xHamster together, plays and downloads videos, and keeps your history,
subscriptions and playlists on your computer. It can't log in to the sites yet.
[The roadmap](ROADMAP.md) explains the plan.

## Trying it

You need [Nix](https://nixos.org) with flakes, and Wayland. The first start takes some minutes,
because everything is compiled.

```sh
# In a clone of this repository:
nix run
nix run . -- some words  # starts with a search
```

| Key | |
|---|---|
| Space, or a click on the video | Play or pause |
| Left, right | Go back or forward 10 seconds |
| Up, down, M | Volume, mute |
| F, or a double click | Fullscreen |
| Escape | Leave fullscreen, or go back |
| / | Search |
| ? | Show all keys |

Pasting the address of a video into the search opens it. Your own plugins go into
`~/.local/share/curiosa/plugins`, as `.wasm` files.

## Working on it

```sh
nix develop
cargo build --profile plugin --target wasm32-unknown-unknown -p plugin-pornhub -p plugin-xhamster
CURIOSA_PLUGINS=target/wasm32-unknown-unknown/plugin cargo run --release -p curiosa
```

The video player also has a small demo of its own:

```sh
cargo run --release -p curiosa-video --example player -- video.mp4  # or a URL
```

[The player's own README](crates/curiosa-video/README.md) explains how to use it in another app.

It prints where the decoded frames are. `DmaBuf` means that they stay on the GPU.

## Tests

```sh
cargo test      # opens its windows in a compositor without a screen
./test-asan.sh  # the same, but also finds memory that is used after it was freed
```
