# How the sites behave

What was learned about PornHub and xHamster, mostly on 2026-12-26. Sites change, so check before you rely
on it. The roadmap has more, under steps 2, 3 and 6.

## Testing with the real sites

Prefer saved pages, made-up sites and the log. The owner asked not to spend time on repeating problems on
the real sites. Someone who reports a problem can send the log, which the [README](../README.md) explains.

If a real request is needed:

- Ask the owner first. It uses their connection, and with a login also their account. Cloud machines
  usually can't reach the sites at all.
- Go slowly, and stop for good at the first refusal, robot check or age check. PornHub refused everything
  after some dozens of quick requests.
- Only read. Never open an address that changes something in an account.
- Report no titles, names, addresses or numbers from an account, and not which section it uses.

These tools keep to that, and print nothing private:

| Tool | For |
|---|---|
| `--example check` | Every function of the plugins |
| `--example login` | Everything that needs a login. The pause and the number of loads can be set |
| `--example outline` | How a page is built, for writing plugins. Only tags, classes and keys |
| `--example download` | One download from each site |
| `crates/curiosa/live-test.sh` | The whole app |

They are in `crates/curiosa-core/examples`, except for the last. Each explains itself at the top of its file.

New code that can't read a page should log how that part is built, with `ids`, `shape` or `json_shape`.
It must never log names, titles, whole addresses or secrets.

## Both

- Where someone connects from matters. From one connection, PornHub showed only its safe-for-work
  catalogue, and xHamster asked for the visitor's age.
- The addresses of MP4 files contain the visitor's IP address. Never log, save or share them.
- Neither showed a Cloudflare check.

## PornHub

- Thumbnail addresses expire, so the library keeps the pictures of its videos. The picture servers want a
  `Referer`.
- There is one HLS playlist per quality. `adaptive.rs` joins them.
- There are two kinds of HLS servers. Those with `.m4s` parts want a `Referer`. Those with `.ts` parts also
  want a `User-Agent`, and otherwise answer 410. Which one answers is luck, so test HLS several times.
- Who someone follows is in three lists: models, pornstars and channels.
- Ordinary users have no single list of their videos, so the plugin says `Unsupported` for them.
- It began to answer 403 to everything after the subscriptions had been checked 4 at a time, while a
  browser on the same connection still worked. A rate limit is likely, but the copied login could also be the reason.
  Since then `checks.rs` is slow and stops after a refusal. Pages of creators load again.

## xHamster

- The addresses of videos are scrambled. The constants come from yt-dlp and change now and then. If all
  videos fail at once, look there first.
- MP4 files redirect to servers under `ahcdn.com`.
- With a login, home, search and creator pages only show the section that the account uses. So the plugin
  asks for them without it.
- Uploaders can be `creators`, `pornstars`, `channels` or ordinary `users`. The page of a user can be for
  friends only.
- When a search finds nothing, it shows unrelated videos and doesn't say so.
