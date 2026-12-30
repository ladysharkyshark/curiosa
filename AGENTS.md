# Working on Curiosa

For every coding agent, and for people. Claude Code reads this through `CLAUDE.md`, and Codex by
itself. Several agents work on this repository in turns, and none of them sees the chats or notes of
the others. So whatever the next one has to know belongs here, in `docs`, or in an issue.

## Where things are

| | |
|---|---|
| [README.md](README.md) | What the app does, how to get it, and how to build it |
| [docs/using.md](docs/using.md) | Its keys, adding sites, and reading its log |
| [ROADMAP.md](ROADMAP.md) | The plan, the architecture, and what was found out on the way |
| [Issues](https://github.com/ladysharkyshark/curiosa/issues) | Everything that is left to do |
| [docs/decisions.md](docs/decisions.md) | What the owner decided. Don't reopen these without a reason |
| [docs/building.md](docs/building.md) | Nix, CI, Android builds, and the tests |
| [docs/flatpak.md](docs/flatpak.md) | Building the Flatpak, and why it is made this way |
| [docs/releasing.md](docs/releasing.md) | How a new version gets to people. Ask the owner before each one |
| [docs/video.md](docs/video.md) | Traps in GStreamer, Wayland and the compositors |
| [docs/sites.md](docs/sites.md) | How the sites behave, and how to test with them without being blocked |
| [docs/text.md](docs/text.md) | How to add or change a text of the apps, or a language |
| [docs/plugin-repos.md](docs/plugin-repos.md) | How plugins are installed and updated from repos |
| [docs/android.md](docs/android.md) | How the Android app is made, and why |
| [docs/design](docs/design/README.md) | The look: colors, fonts and icons |

Read the document for the part that you change. The crates and what each must not know about are in the
roadmap, under "Crates".

## Taking an issue

Only one agent works on an issue at a time.

1. Fetch, and look for issues that are taken: `gh issue list --label "status: in progress"`. Leave those
   alone, and also what they say they are changing.
2. Take an open issue with the highest priority, and of those the one in the earliest milestone, unless
   the owner named one. Skip `status: blocked`, `status: later` and `status: needs decision`. With `status: needs
   owner`, prepare what you can, and ask.
3. Add the label `status: in progress`, and comment which agent you are and which files or crates you
   expect to change. All agents may share one GitHub account, so the assignee says nothing.
4. Work in a git worktree of your own. Never change a checkout that someone else uses.
5. Push to `master`. No pull requests, unless the owner asks for one. If `master` moved, rebase your own
   unpushed commits onto it. Never force-push `master`.
6. Close the issue once its "Done when" is true, with a comment that says what was tested, and how. If
   something was only tested with made-up sites, say so.

**If you have to stop early**, such as at a usage limit: push unfinished work to the branch
`wip/ISSUE-NUMBER`, not to `master`. Comment what is done, what isn't, and what you learned. Then
remove `status: in progress`. Push small finished pieces to `master` as you go, so that little is lost.

An issue marked `status: in progress` without a commit or comment for a day is probably abandoned. Ask
the owner before you take it over.

New work that you find on the way gets an issue of its own, with the labels that the others have. It
should make sense to someone who has only read the repository.

## Checks before a push

```sh
nix develop
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked
cargo doc --workspace --no-deps --locked
cargo test --workspace --locked
```

With `RUSTFLAGS=-Dwarnings` and `RUSTDOCFLAGS=-Dwarnings`, as in CI. Also run:

| After changes to | |
|---|---|
| `curiosa-video` | `./test-asan.sh` |
| `curiosa-core` | `./android.sh` |
| `android` or `curiosa-android` | `android/build.sh :app:lintRelease :app:testSampleUnitTest` |
| `flake.nix` or dependencies | `nix build` |
| Rust dependencies | `./licenses.sh` |

While you fix something, only repeat the tests that failed. A change to documents needs none of this.

Then look at the newest run of CI on GitHub, because it also tests what your computer can't. [docs/building.md](docs/building.md)
says what each job does.

## Changelog and releases

If people notice your change, add a line below "Next" in [CHANGELOG.md](CHANGELOG.md) in the same commit.

**Ask the owner before every release**, and wait for a yes to that one. Raising the version on `master` starts a release
by itself, and it can't be taken back, so don't push that before. [docs/releasing.md](docs/releasing.md) has the steps.

## Working with the owner

- They are an experienced Rust programmer, and want to follow the work: say what you do, what you found and what you
  fixed. Keep it short.
- Decide small things that are easy to change later by yourself, and say what you chose. Write it into
  [docs/decisions.md](docs/decisions.md), below "Chosen on the way".
- Ask first about what people see, such as a new page or another behavior. Show a sketch or a picture of it, with
  your recommendation. The same goes for changes to the plugin interface.
- Look for the reason of a problem in the log and the code first. Ask for a log instead of trying to repeat it.
- What a person has to try, such as how something feels on a real phone, stays open until they said so. Don't write
  that it works before.

## Rules

- **The repository is public.** Commits, issues, test pages and logs must have no cookies, tokens, IP
  addresses, account names, real titles or names of performers, or anything about the owner's accounts
  or computer. The addresses of streams contain the visitor's IP address.
- **Ask before anything that reaches the sites with the owner's login.** Tests without it may use the owner's
  connection, slowly. Read [docs/sites.md](docs/sites.md) first. Fix site problems from the log and saved pages when possible.
- **Delete the files of your tests** when you are done with them, also on the owner's computer, without asking. Only
  those that you made yourself. Never touch the library, the downloads or the logins of the installed app: tests use
  folders of their own.
- **Ask before you open a window** on the owner's desktop. The tests don't: they use a compositor
  without a screen.
- Site-specific code only goes into `plugins`. What Android would also need goes into `curiosa-core`,
  not into `curiosa`.
- `unsafe` is only allowed in `crates/curiosa-video/src/wayland.rs`. See "Unsafe code" in the roadmap.
- Every fixed bug gets a test that fails without the fix.
- Use existing libraries instead of writing the same again, in their newest versions. Read their
  documentation or source instead of guessing an API.
- Tools come from the flake. Never ask anyone to install something globally.
- Free software only.

## Style

- `rustfmt.toml` decides the formatting. Public items of the libraries have documentation.
- Comments and documents are in plain, short English. Comments say why, not what.
- Text in the apps is plain too, in American English. It says what happened and what someone can do. All of
  it is in the Fluent files of `crates/curiosa-core/i18n`, never in the code. See [docs/text.md](docs/text.md).
- A commit message says what changes for the user or developer, such as "Read who someone follows on
  PornHub if they are channels". The reason goes below it.
- When behavior or a plan changes, change the README, the roadmap or `docs` in the same commit.

## For Codex

- What only concerns the owner's computer can't be in this repository. If it is written down, it is in
  `~/.codex/AGENTS.md`, which Codex reads by itself. New notes of that kind belong there too.
- Notes of Claude's that only Claude can see were compared with this repository on 2026-12-30, and what was missing
  was added. So if something isn't written here, in `docs` or in an issue, ask the owner.

- Start it inside the development shell: `nix develop --command codex`. Commands then have all tools, and
  don't have to run `nix` themselves.
- Its sandbox decides what works. This was tried with version 0.180.0 on a cloud machine without a GPU:

  | | By default | With `network_access = true` |
  |---|---|---|
  | Editing files, building | Works | Works |
  | Downloading crates, `gh`, `git push` | Refused | Works, if the credentials can be reached |
  | Tests with a compositor (`curiosa-video`, `curiosa --test app`) | Fail, because the sandbox refuses every socket | `curiosa-video` passes. The app's test wasn't tried |
  | `git commit` | Refused, because `.git` is read-only | Refused too |

  Ask for approval for what is refused. A test that fails with `Operation not permitted` or `failed to add
  socket` says nothing about the code. Run it again outside the sandbox before you change anything.
- The network setting belongs into the owner's own `~/.codex/config.toml`, not into this repository:

  ```toml
  [sandbox_workspace_write]
  network_access = true
  ```
