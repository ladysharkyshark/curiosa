# Plugin repos

How plugins from repos work. It was planned on 2026-12-27, the owner agreed to it, and it is built. When something
changes, change this document.

| Built | Where |
|---|---|
| The index, addresses, and the check of a signed plugin | `crates/curiosa-core/src/repo.rs` |
| Installing, exchanging, going back and removing | `crates/curiosa-core/src/plugins.rs` |
| Reading repos, and the daily check | `crates/curiosa-core/src/plugins/check.rs` |
| What is installed, in the library | `crates/curiosa-core/src/library/plugins.rs` |
| The page in the settings of the Linux app | `crates/curiosa/src/plugins.rs` |
| The same on Android | `PluginsPage.kt` in `android` |

`crates/curiosa-core/tests/plugins.rs` tests the rules below with made-up repos. The real one is
[curiosa-plugins](https://github.com/ladysharkyshark/curiosa-plugins).

A plugin repo is a Git repository with one `index.json` and signed `.wasm` files. The core reads it over
HTTPS, checks each signature against the author's pinned key, and changes to a new plugin while the app
runs. Sites change often, and a fix then reaches people without a new version of the app.

## Format

```
index.json
pornhub-3.wasm
pornhub-3.wasm.minisig
```

```json
{
  "format": 1,
  "name": "Curiosa's own plugins",
  "plugins": [{
    "id": "pornhub",
    "name": "PornHub",
    "key": "U0…",
    "releases": [{ "version": 3, "api": "0.1" }]
  }]
}
```

- **The index is only a list, and isn't signed.** What counts is inside the signed `.wasm`: `get-info`
  returns the ID, the version and the hosts. They have to match the index. So there are no manifests or
  hashes, because the signature covers the whole file.
- **Files are named `ID-VERSION.wasm`.** The core makes that name itself, and never takes a path from the
  index. IDs only have `a-z`, `0-9` and `-`, and at most 32 characters.
- **Signatures have the format of minisign.** The crate `minisign-verify` checks them. Authors sign with
  the normal tool. `key` is the public key as minisign prints it. Both kinds of keys work: Ed25519, which
  start with `RW`, and SLH-DSA, which start with `U0` and are the default since minisign 2. Signatures of
  files that weren't hashed first, which old versions made, are refused. Minisign calls the signatures
  of new keys `.minisig2`, but in a repo all are `.minisig`.
- **Versions are whole numbers**, and higher is newer. `info` in the plugin interface gets a field
  `version` for them.
- **`api` is the major and minor version of the package `curiosa:plugin`** in `plugin.wit`. Any change of
  the interface can stop compiled plugins from loading, so every change needs a new minor version while
  the major one is 0. A test fails if the file changes without that, because it compares it with the
  copy in `crates/curiosa-core/tests/interface`. The app takes the newest release that has its own
  `api`.
- **Published files never change.** A new version is a new file. An author keeps the last release of
  every `api` that people still use.
- Unknown fields are ignored. An unknown `format` is an error that says to update the app.

## Reading a repo

There is no Git library, because it would be a large dependency that also has to build for Android. The
core turns an address into the one of the raw files:

| Someone pastes | The core reads |
|---|---|
| `https://github.com/OWNER/REPO` | `https://raw.githubusercontent.com/OWNER/REPO/HEAD/` |
| `https://gitlab.com/OWNER/REPO` | `https://gitlab.com/OWNER/REPO/-/raw/HEAD/` |
| Anything else | That address, which has to be the folder with `index.json` |

Both forms of `HEAD` answered on 2026-12-27. GitHub lets caches keep a file for 5 minutes, which is
harmless, because files don't change and only the index can be old.

Only HTTPS, also after redirects. An index has at most 1 MiB and a plugin at most 16 MiB. Requests carry
no login of any site.

## Rules

**Keys**

- The key is pinned at the first install. An update that is signed with another key is refused.
- The key of our own plugins comes with the app, so for them not even the first install has to trust the
  repo.
- An ID that nobody had is logged out at the first install, in case an own file left a login behind.
- A lost key means: remove the plugin and install it again. There is no way to replace a key.

**IDs**

- A site ID belongs to one key. A plugin with the same ID and another key can't be installed until the
  present one is removed. Otherwise it would act with someone's login.
- Removing a plugin also removes the login and the settings of its site, for the same reason. History,
  subscriptions and playlists stay.
- The plugins that come with the app can't be removed, only turned off. Their IDs belong to our key.

**Updates**

- They install by themselves, once a day, for every repo. After a problem with the network, it tries
  again after an hour. "Check now" does it at once.
- If an update has a host in `site-hosts` or `media-hosts` that the installed version hasn't, the app
  asks first and names the new hosts. Someone's login is sent to `site-hosts`. The update is downloaded
  already, and waits on the disk.
- A server that someone typed into the plugin's settings is not one of these hosts. An update can't
  change it. The question before installing says that the plugin will also connect to it.
- A repo can't offer a version below the highest one that was installed. Only the person can go back.
- After going back, the version that was left is skipped, and a newer one installs again.
- A new version has to load, and to match the index, before it replaces the old one. The current and the
  previous file are kept.
- If the app itself was updated and has another `api`, installed plugins no longer load. Then it checks
  at once, and uses the plugin that came with the app until then, if there is one.

**Installing something new** has two steps, because the hosts are only in the signed file.
`Core::prepare_plugin` downloads and checks it, so that the app can show the hosts and the key.
`Core::install_plugin` then installs exactly that file.

**Files** from repos are in `~/.local/share/curiosa/plugins-from-repos`. They are complete before the
library knows of them, and are checked again at every start. A damaged one is skipped, and the next
check repairs it. Calls that run during an exchange finish with the old plugin.

**Which file is used**, if several have the same ID:

1. Someone's own file in `~/.local/share/curiosa/plugins`. It needs no signature, and is for development.
2. The version that someone went back to.
3. The highest version of the installed one and the one that came with the app. If they are equal, the
   one that came with the app.

**What this can't prevent**: for other authors' plugins, the first install trusts the key that the repo
shows. A repo can also hide updates. It can't fake them.

## Our own repo

The published files go into a public repository of their own, `curiosa-plugins`, so that old binaries
don't fill up this one. The source stays in `plugins/`. All of them still come with the app too, so that
a first start works without network.

The owner signs on their own computer, with a key behind a password. An agent may prepare a release, but
never asks for the password. The owner wants GitHub to do it instead, which is prepared but switched off:
see "Publishing from GitHub".

`nix run .#publish -- FOLDER` does it, from the crate `curiosa-publish`. Other authors use the same
command with their own `.wasm` files. Its guide is in the documentation of `curiosa-plugin`.

- It builds our plugins, signs the new versions, and adds them to `index.json`. It doesn't commit or push.
- A plugin whose file changed but whose version didn't is an error, and then nothing changes. That can
  happen without a change to the plugin itself: after an update of Rust or a library, or when only a
  comment in `curiosa-plugin` changed, because the files contain line numbers. Then it needs a new version
  too, or stays out: name only the other `.wasm` files.
- A new plugin interface changes every plugin's file, so raise the version of all of them in that commit.
- Our key is `~/.minisign/curiosa-plugins.key`, apart from other keys of the owner. We use the new kind
  of key, because a key can't be replaced later.

### Publishing from GitHub

**This is switched off** until the owner does the first step of
[#55](https://github.com/ladysharkyshark/curiosa/issues/55).

[plugins.yml](../.github/workflows/plugins.yml) publishes every plugin with a new version once CI passes on
`master`. So raising the version in a plugin's `lib.rs` is all it takes, without anyone's approval.

1. One job builds the plugins without a cache, and `publish --unsigned` finds out which are new. It has no key.
2. Another one has the key. It runs [sign-plugins.sh](../release/sign-plugins.sh), Nix, Git and minisign,
   but none of our dependencies' code. It checks the signatures against the key in the app, and pushes.

- A plugin whose file changed without a new version is left out, and the summary of the run says so. If its
  plugin interface is another one than the published version has, the run fails until the version is raised.
- If someone published from their computer at the same time, the push is refused. The next push to `master`
  that passes CI tries again.
- `nix run .#publish` keeps working on the owner's computer. Pull `curiosa-plugins` before using it.

**The key.** Apps only accept the key that they know, and it can't be replaced. So GitHub gets a copy of the
same one, in the environment `plugins`, which only gives it to jobs on `master`.

- **Anyone who can push to `master` could then misuse it**, by changing the workflow. That includes every
  coding agent with the owner's access to GitHub. Apps install updates of plugins by themselves within a
  day, and nobody approves them. A plugin still only reaches the hosts that it names, and the app asks
  before new ones.
- If the key leaks, only a new version of the app can stop trusting it.
- A second key, which can only push to `curiosa-plugins`, is there too. Without the first one it can't make
  apps accept anything.
- So never change `plugins.yml` or `sign-plugins.sh` so that anything else gets the keys, and never print them.

**Switching it on** is for the owner alone, because it needs the key and its password:

```sh
nix run github:ladysharkyshark/curiosa#share-plugin-key
```

It needs `gh` to be logged in. [share-plugin-key.sh](../release/share-plugin-key.sh) checks the key, gives GitHub
a copy without the password, and sets the variable `PUBLISH_PLUGINS`. The key on the computer stays as it is.
It can run again if it stops in the middle. To switch it off, and to take the keys away from GitHub:

```sh
gh variable delete PUBLISH_PLUGINS --repo ladysharkyshark/curiosa
gh api -X DELETE repos/ladysharkyshark/curiosa/environments/plugins
```

## Not in this version

Replacing a key without reinstalling, private repos, a search across repos, repos in the export of the
library, and any promise that the plugin interface stays the same.
