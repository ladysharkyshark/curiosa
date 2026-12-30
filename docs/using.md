# Using Curiosa

## First steps

- The first page says that Curiosa is for adults, and lists the sites. Turn off those that you don't want.
  Nothing is loaded before you press "I'm an adult. Show me". The page doesn't appear again.
- PornHub, xHamster, XVideos and RedGIFs work at once, without an account. RedGIFs is only in Shorts.
- "Settings" lists the sites too. There you turn them on or off later.
- Lewdex is only for people who have a [Lewdex](#your-own-server) server of their own. Without one, ignore it.
- The button to subscribe follows someone in Curiosa. The site doesn't learn of it unless you turn that on.
- Some sites show less, or nothing, depending on the country you connect from. Curiosa says so then, and can't
  change it.

## Logging in

Only needed for your favorites on a site, for whom you follow there, and for its recommendations for you. Open the
site in the settings:

- **On Linux**, log in to the site in your browser first, then press "Copy from Firefox", or whichever browser it is.
  Curiosa never sees the password.
- **On Android**, the site's own page opens inside Curiosa. Log in there, and then press "I'm logged in".
- **For Lewdex**, make a token on your server and paste it.

The page of the site also has "Copy my subscriptions", and switches for what the site is told. All of those are
off at first.

## Keys on Linux

| Key | |
|---|---|
| Space, or a click on the video | Play or pause |
| Left, right | Go back or forward 10 seconds |
| Up, down, M | Volume, mute |
| Up, down in Shorts | Previous or next one, as with the mouse wheel |
| < > | Slower or faster |
| C, Q | Subtitles, quality |
| F, or a double click | Fullscreen |
| N | Next video of a playlist |
| S, P, D | Subscribe, add to a playlist, download |
| / | Search |
| R | Load a list again |
| I, L | Go incognito, lock |
| Escape | Leave fullscreen, or go back |
| Tab, Enter | Go to the next button in the settings, and press it |
| ? | Show all keys |

Pasting the address of a video into the search opens it.

Curiosa remembers what the sites answered for up to an hour, so that it doesn't ask them for the same
again. So a list can be a little old. R, or the button next to the search, loads a new one.

## Links from other apps

On Android, Curiosa can open links to videos on PornHub, RedGIFs, xHamster and XVideos. Press "Open links to videos"
in the settings. On the page that opens, press "Add link", which some phones call something else, and allow the sites. For each there are two entries: `*.pornhub.com` is for
`www.pornhub.com` and the languages, and `pornhub.com` for links without either.

Some browsers keep a link to themselves, above all if it leads to the site that is open already. Then share it, and
choose Curiosa. That also works for creators and niches, and for the sites of other plugins.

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
The format of a repository is in [plugin-repos.md](plugin-repos.md).

Your own plugins go into the folder `plugins` where [Curiosa keeps its things](#what-is-kept-and-where), as `.wasm`
files. They need no signature.

### Your own server

[Lewdex](https://github.com/ladysharkyshark/lewdex) is a server for your own videos. Enter its address on the page of
Lewdex in the settings. It has to start with `https://`.

## What is kept, and where

| | |
|---|---|
| Linux, from Flatpak | `~/.var/app/io.github.ladysharkyshark.curiosa/data/curiosa` |
| Linux, with Nix | `~/.local/share/curiosa` |
| Downloads on Linux | `Curiosa` in your folder for videos, unless you choose another one |
| Android | Inside the app. Uninstalling it deletes everything, also the downloads |

- To move to another device, or before you uninstall Curiosa, use "Export" in the settings, and "Import" on the other
  one. The file has your history, subscriptions, niches, playlists and AI marks, and everyone who gets it can read it.
  Settings, logins and downloads aren't in it.
- On Android, "Save a copy" puts a download into a folder that you choose.
- Curiosa doesn't encrypt anything, also not with "Lock Curiosa". On a computer, someone who can read your files can
  read the history and use the logins.
- Curiosa only contacts the sites, the servers of their videos and pictures, and once a day the repositories that plugins
  come from, which is GitHub for ours. The sites see your IP address, as in a browser, also while you're incognito.
- "Delete everything" in the settings deletes the history, the playlists and the subscriptions.

## When something doesn't work

The log says what Curiosa asks the sites and what they answer:

```sh
# Flatpak
flatpak run --env=RUST_LOG=curiosa=debug io.github.ladysharkyshark.curiosa 2> curiosa.log
# Nix
RUST_LOG=curiosa=debug nix run github:ladysharkyshark/curiosa 2> curiosa.log
```

With `curiosa_plugin::pornhub=debug` instead, it is only about one site, by the ID of its plugin. On Android, the log
is under "Settings", and can be shared from there.

```
DEBUG curiosa_plugin::pornhub] #7 subscriptions with a login
DEBUG curiosa_plugin::pornhub] #7.1 GET www.pornhub.com/users/*/channel_subscriptions: 403, 1 kB, 0.31 s
DEBUG curiosa_plugin::pornhub] #7 subscriptions: failed: RequestError::Status(403), 0.35 s
```

`#7` is one call of the plugin, and `#7.1` its first request. A second line about `#7.1` says how it was
sent: the version of HTTP, which browser Curiosa looked like, whether the connection was new, how long the
site took, and the names of the cookies. After a refusal, a third line describes the page that came instead.
On Android, it also has what someone opened and what the video servers answered.

If a plugin can't read something on a page, it says how that part is built. Names, titles, cookies and whole
addresses are left out, but look through a log before you share it: some classes on a page can say what section or country it is.
