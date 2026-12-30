# Releasing

A release has the same version for both apps. Android gets a signed APK on GitHub's
[releases page](https://github.com/ladysharkyshark/curiosa/releases), where
[Obtainium](https://obtainium.imranr.dev) finds it and keeps the app up to date. Linux gets a
[Flatpak](flatpak.md) there, and a tag, so that `nix run github:ladysharkyshark/curiosa/v1.2.3` starts exactly that
version. The Flatpak is signed with [a key of its own](#the-flatpaks-key), and GitHub Pages gets a repository that it
updates from.

It works like the releases of [Obelus](https://github.com/ladysharkyshark/obelus), except that nothing
waits for an approval on GitHub. The owner says yes before the version is raised instead, since 2026-12-30.

## Making one

Several changes can share a release. Changes without a raised version can go to `master` at any time.

1. Look through the list below. Then tell the owner what would be in the release, and **wait for a yes**. It counts for
   this release only.
2. In [CHANGELOG.md](../CHANGELOG.md), change the heading "Next" to the new version, such as `## 1.2.3`.
3. In `Cargo.toml`, write the same version below `[workspace.package]`. Run `cargo update --workspace`, so that
   `Cargo.lock` has it too.
4. Push to `master`. Once CI passes there, [release.yml](../.github/workflows/release.yml) signs and
   publishes what CI built. If CI fails or is canceled, the next push that passes releases it.
5. Look whether the release is on GitHub. If a job of "Release" failed without a fault of ours, run it again on the
   page of that run.

Raise the last number for fixes, the middle one for something new, and the first one when the owner says so. Version 1 is
[#16](https://github.com/ladysharkyshark/curiosa/issues/16).

**Nothing can be taken back.** Phones that have a version keep it, and Android refuses to go back to a lower one.
The way to undo a bad release is another release.

### Before every release

CI can't test these:

- `master` has nothing half-finished that people would see.
- Databases of the version before still open. Every change to the library has a test for that. For Android, CI also
  updates the last release in an emulator, and looks whether a subscription, a playlist, the
  history, a download and a setting are still there (`UpdateTest.kt`). If you add something else that people keep,
  add it there.
- After changes to plugins or networking: search, open a video and play it on the sites that changed
  (`--example check` and `crates/curiosa/live-test.sh`). Read [sites.md](sites.md) first.
- After changes to `curiosa-video`: 1080p and 4K H.264, and AV1, stay in `DmaBuf` on a computer with a GPU, and
  someone looked at the picture while scrolling, resizing and in fullscreen.
- If the interface of the plugins changed, the owner has published the plugins for it. They do that on their
  laptop with `nix run .#publish`, until they let [GitHub do it](plugin-repos.md#publishing-from-github). Both
  apps come with the newest plugins anyway.

### Writing the changelog

Add a line below "Next" in the same commit as the change. If there is no "Next", put it above the newest version.
Write for people who use the app: what they can do now, or what doesn't go wrong any more. Leave out what only
developers notice.

## Libraries and their licenses

The page "About" of both apps lists the licenses of everything inside them. The builds make the lists, so nobody has to
update them:

- `./licenses.sh` lists the Rust crates. Gradle, the Flatpak's manifest and `flake.nix` run it. With only
  `cargo run`, the Linux app has no list, because it takes more than a minute.
- If a crate has a license that isn't in `deny.toml` yet, the build stops, so that someone looks at it. If it is free,
  add it there.
- Cargo doesn't know about C code, fonts and icons. They are in `licenses.sh` itself.
- Gradle finds its own libraries. If one has a license that isn't allowed yet, the build stops, and
  `android/app/build.gradle.kts` says what to do.

## The signing key for Android

Android only installs an update that is signed with the same key as the installed app. If the key is lost,
nobody can update any more. If someone else gets it, they can make updates that phones accept.

- The key and its password are secrets of the environment `release` on GitHub, which only gives them to jobs
  on `master`. GitHub never shows them again. The owner has the only other copy, in a password manager.
- The job that has the key runs none of our dependencies' code. CI builds the app, without the
  key and without files of earlier runs, and the release signs exactly that file.
- **Anyone who can push to `master` could misuse the key**, by changing the workflow. That includes every
  coding agent with the owner's access to GitHub. Obelus asks a person each time to prevent that. The owner
  decided against it for Curiosa.
- The SHA-256 fingerprint of its certificate is public, and `apksigner verify --print-certs` shows it for any APK:
  `19c841d8a14e82028f6ef3ace40bbedd4aa5e527ae9dd6612b3b005a78bd2613`
- So never change `release.yml` or `release/sign.sh` so that anything else gets the key, and never print it.

### Making it

The owner did this on 2026-12-29, before the first release. It is only needed again if the key is lost, and then
everyone has to install the app anew:

```sh
nix run github:ladysharkyshark/curiosa#make-release-key
```

It needs `gh` to be logged in. [make-key.sh](../release/make-key.sh) makes a key with a random password, sets up
the environment on GitHub, and leaves both files in `~/curiosa-release-key`. They belong in a password
manager, and then the folder can go. If it stops in the middle, delete the folder and start again. It refuses
to replace a key that GitHub has.

## The Flatpak's key

An installed Flatpak only takes updates that are signed with the key it was installed with. If the key is lost, everyone
has to remove the app and install it again.

- The owner made it on 2026-12-30. This is only needed again if it is lost:

  ```sh
  nix run github:ladysharkyshark/curiosa#make-flatpak-key
  ```

  It needs `gh` to be logged in. [make-flatpak-key.sh](../release/make-flatpak-key.sh) switches on GitHub Pages, sets up
  the environment `flatpak`, and leaves the key in `~/curiosa-flatpak-key`. It belongs in a password manager, and then the
  folder can go. If it stops in the middle, delete the folder and start again. It refuses to replace a key that GitHub
  has.
- **No agent makes this key, sees it or asks for it.** What is above about misusing the key for Android counts here too.
- The job that signs the Flatpak doesn't have the key for Android, and the job for Android doesn't have this one. The
  job that writes to GitHub Pages has neither.
- The variable `FLATPAK_FINGERPRINT` of the repository switches the signing on. Without it, a release has the Flatpak
  as CI built it, and nothing changes on GitHub Pages. Don't remove it after the first signed release: installed
  Flatpaks would stay at their version.
- The address of the site can't change either, because every installed Flatpak asks there.

If the job `pages` fails, the release is there but installed Flatpaks don't find it. Run the job again.

## The trial app

`android/build.sh :app:assembleTrial` makes an app with another ID and a key that isn't secret. So a release is
installed beside it, and has data of its own. History, subscriptions and playlists move with the export and import in
the settings. Logins, settings and downloads don't.
