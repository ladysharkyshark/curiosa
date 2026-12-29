# Using Curiosa

## Keys on Linux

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

## Links from other apps

On Android, Curiosa can open links to videos on PornHub, RedGIFs, xHamster and XVideos. Press "Open links to videos"
in the settings, and allow the sites on Android's page. For each there are two entries: `*.pornhub.com` is for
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
