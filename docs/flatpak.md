# The Flatpak

For people without Nix. Each release has it as `curiosa-VERSION.flatpak`, which doesn't update by itself. The build
file is [flatpak/io.github.ladysharkyshark.curiosa.yml](../flatpak/io.github.ladysharkyshark.curiosa.yml).

## Building it

Nix has the tools, and the script keeps everything out of your own Flatpaks. It downloads several GB.

```sh
nix shell nixpkgs#flatpak nixpkgs#flatpak-builder --command flatpak/build.sh curiosa.flatpak
env FLATPAK_USER_DIR=$HOME/.cache/curiosa-flatpak flatpak run --user io.github.ladysharkyshark.curiosa
```

CI builds it on every push, and keeps the file at the bottom of the page of the run.

- Don't start it inside `nix develop`. The variables for drivers there also reach the sandbox, and turn off
  hardware decoding.
- `flatpak-builder` from Nix calls `fusermount`. If a computer only has `fusermount3`, put a link with the other
  name into a folder in `PATH`.

## How it is made

- The runtime has GStreamer, the graphics drivers, and H.264 and AAC through its extension `codecs-extra`. We add
  our patched plugins, those that read MP4, HLS and H.264, and their libraries. They are found first, because the
  runtime looks in `/app/lib` first.
- These read what comes from the sites, and most of GStreamer's security fixes are in them. So the build file has the
  newest version of GStreamer with the same first two numbers as the runtime's. Update it when there is
  [a new one](https://gstreamer.freedesktop.org/releases/). The decoders are the runtime's, which people update with
  `flatpak update`.
- Rust comes from rust-lang.org, because the app often needs a newer one than Flathub has. It isn't installed in
  `/app`: flatpak-builder strips the files there, and that breaks the compiler.
- Logins can only be copied from browsers like Firefox. Those like Chromium need the desktop's keyring, which has every
  password in it. The owner decided to skip that for now.
- It has a library of its own, below `~/.var/app`. Export and import move the history, subscriptions and playlists.
- An unfinished download is a hidden file in the folder where the video will be, as without Flatpak.

## Checked on a real GPU

On the owner's laptop, with an AMD GPU and niri: videos from the sites play with sound, a login from Firefox can be
copied, and H.264 and AV1 test videos are decoded by the hardware.
