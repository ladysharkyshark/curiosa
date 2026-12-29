# The Flatpak

For people without Nix. It isn't part of a release yet: see
[#14](https://github.com/ladysharkyshark/curiosa/issues/14). The build file is
[flatpak/io.github.ladysharkyshark.curiosa.yml](../flatpak/io.github.ladysharkyshark.curiosa.yml).

## Building it

Nix has the tools, and `FLATPAK_USER_DIR` keeps everything out of your own Flatpaks. It downloads several GB.

```sh
nix shell nixpkgs#flatpak nixpkgs#flatpak-builder
export FLATPAK_USER_DIR=$HOME/.cache/curiosa-flatpak
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
cd flatpak
flatpak-builder --user --install-deps-from=flathub --install --force-clean --repo=repo build \
  io.github.ladysharkyshark.curiosa.yml
flatpak run --user io.github.ladysharkyshark.curiosa
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  repo curiosa.flatpak io.github.ladysharkyshark.curiosa
```

- Don't start it inside `nix develop`. The variables for drivers there also reach the sandbox, and turn off
  hardware decoding.
- `flatpak-builder` from Nix calls `fusermount`. If a computer only has `fusermount3`, put a link with the other
  name into a folder in `PATH`.

## How it is made

- The runtime has GStreamer, the graphics drivers, and H.264 and AAC through its extension `codecs-extra`. We only
  add our patched plugins and `libgstwayland`. They are found first, because the runtime looks in `/app/lib` first.
- The version of GStreamer in the build file has to be the runtime's.
- Rust comes from rust-lang.org, because the app often needs a newer one than Flathub has. It isn't installed in
  `/app`: flatpak-builder strips the files there, and that breaks the compiler.
- Logins can only be copied from browsers like Firefox. Those like Chromium need the desktop's keyring, which has every
  password in it. The owner decided to skip that for now.
- It has a library of its own, below `~/.var/app`. Export and import move the history, subscriptions and playlists.
