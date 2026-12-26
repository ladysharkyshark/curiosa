# Curiosa

An app for Linux that browses, plays and downloads porn from several sites in one place. Early days:
so far there is only the video player. [The roadmap](ROADMAP.md) explains the plan.

## Trying the video player

You need [Nix](https://nixos.org) with flakes, and Wayland.

```sh
nix develop
cargo run --release --example player -- video.mp4  # or a URL
```

[The player's own README](crates/curiosa-video/README.md) explains how to use it in another app.

It prints where the decoded frames are. `DmaBuf` means that they stay on the GPU.

## Tests

```sh
cargo test      # opens its windows in a compositor without a screen
./test-asan.sh  # the same, but also finds memory that is used after it was freed
```
