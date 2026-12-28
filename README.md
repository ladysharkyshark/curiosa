# Curiosa

An app for Linux that browses, plays and downloads porn from several sites in one place. Early days:
so far it searches PornHub, xHamster and XVideos together, plays and downloads videos, has a page for shorts
from PornHub and RedGIFs with niches to follow, and keeps your history, subscriptions and playlists on
your computer. It can use your accounts there to show your favorites
and who you follow, and tell the sites what you watch and like if you want that. [The roadmap](ROADMAP.md) explains the plan, and
[the issues](https://github.com/ladysharkyshark/curiosa/issues) are what is left to do.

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
| Up, down in Shorts | Previous or next one, as with the mouse wheel |
| F, or a double click | Fullscreen |
| Escape | Leave fullscreen, or go back |
| / | Search |
| R | Load a list again |
| Tab, Enter | Go to the next button in the settings, and press it |
| ? | Show all keys |

Pasting the address of a video into the search opens it.

Curiosa remembers what the sites answered for up to an hour, so that it doesn't ask them for the same
again. So a list can be a little old. R, or the button next to the search, loads a new one.

## More sites

Every site is a plugin. To add one that someone else made, open the settings, paste the address of their
Git repository below "Where plugins come from", and press "Add". What it has is then under "Add a site".
Before Curiosa installs something, it shows where the plugin may connect to, and the key of its author.
Updates install by themselves once a day, and only if they are signed with the same key. If one wants to
connect to new addresses, it waits until you press "Update".

"Settings" next to a site opens its own page. There you log in, change what the plugin lets you change,
and go back to its previous version or remove it. Some sites run on many servers, and need the address of
yours there first.

Only add repositories of people you trust: if you log in to a site, its plugin's servers get that login.
The format of a repository is in [docs/plugin-repos.md](docs/plugin-repos.md).

Your own plugins go into `~/.local/share/curiosa/plugins`, as `.wasm` files. They need no signature.

## When something doesn't work

The log says what Curiosa asks the sites and what they answer:

```sh
RUST_LOG=curiosa=debug nix run 2> curiosa.log
RUST_LOG=curiosa_plugin::pornhub=debug nix run  # only one site, by the ID of its plugin
```

```
DEBUG curiosa_plugin::pornhub] #7 subscriptions with a login
DEBUG curiosa_plugin::pornhub] #7.1 GET www.pornhub.com/users/*/channel_subscriptions: 403, 1 kB, 0.31 s
DEBUG curiosa_plugin::pornhub] #7 subscriptions: failed: RequestError::Status(403), 0.35 s
```

`#7` is one call of the plugin, and `#7.1` its first request. A second line about `#7.1` says how it was
sent: the version of HTTP, which browser Curiosa looked like, whether the connection was new, how long the
site took, and the names of the cookies. After a refusal, a third line describes the page that came instead.
On Android, the log is under "Settings", and also has what someone opened and what the video servers
answered.

If a plugin can't read something on a
page, it says how that part is built. Names, titles, cookies and whole addresses are left out, but
look through a log before you share it: some classes on a page can say what section or country it is.

## Working on it

[AGENTS.md](AGENTS.md) says how to take an issue and what to check before a push. It is for people too.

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

## Tests

```sh
cargo test      # opens its windows in a compositor without a screen
./test-asan.sh  # the same, but also finds memory that is used after it was freed
```
