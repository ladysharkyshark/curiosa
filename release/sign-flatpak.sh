#!/usr/bin/env bash
# Signs the Flatpak for a release, and makes the site that it updates from:
#
#     release/sign-flatpak.sh UNSIGNED.flatpak SIGNED.flatpak SITE
#
# Takes the key from FLATPAK_KEY, and its fingerprint from FLATPAK_FINGERPRINT. release/make-flatpak-key.sh
# gives them to GitHub. It needs `flatpak`, `gpg` and `ostree`, and runs nothing of the app.
set -euo pipefail
unsigned=$1
signed=$2
site=$3
id=io.github.ladysharkyshark.curiosa
# Every installed Flatpak asks here for updates, so it has to stay the same.
url=${FLATPAK_SITE:-https://ladysharkyshark.github.io/curiosa}
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

if [[ -z ${FLATPAK_KEY:-} || -z ${FLATPAK_FINGERPRINT:-} ]]; then
    echo "There is no key to sign with. docs/releasing.md says how to make it." >&2
    exit 1
fi

GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill all || true; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --import <<<"$FLATPAK_KEY"
# Installed Flatpaks refuse updates that are signed with another key.
if ! gpg --batch --list-secret-keys --with-colons | grep -q "^fpr:*$FLATPAK_FINGERPRINT:$"; then
    echo "This isn't the key that the installed Flatpaks expect." >&2
    exit 1
fi
gpg --batch --export "$FLATPAK_FINGERPRINT" >"$GNUPGHOME/public.gpg"
sign=(--gpg-sign="$FLATPAK_FINGERPRINT" --gpg-homedir="$GNUPGHOME")

# Only has this version. That keeps the site far below the 1 GB that GitHub allows.
mkdir "$site"
repo=$site/repo
ostree init --repo="$repo" --mode=archive
flatpak build-import-bundle "${sign[@]}" --no-update-summary "$repo" "$unsigned"
refs=$(ostree refs --repo="$repo")
if [[ $refs != "app/$id/x86_64/master" ]]; then
    echo "This isn't Curiosa: $refs" >&2
    exit 1
fi
flatpak build-update-repo "${sign[@]}" --title=Curiosa --homepage=https://github.com/ladysharkyshark/curiosa \
    --default-branch=master --generate-static-deltas "$repo"

# Whoever installs this file gets the updates too.
flatpak build-bundle "${sign[@]}" --repo-url="$url/repo" --gpg-keys="$GNUPGHOME/public.gpg" \
    --runtime-repo="$flathub" "$repo" "$signed" "$id"

cat >"$site/curiosa.flatpakref" <<END
[Flatpak Ref]
Name=$id
Branch=master
Title=Curiosa
Homepage=https://github.com/ladysharkyshark/curiosa
Url=$url/repo
SuggestRemoteName=curiosa
RuntimeRepo=$flathub
IsRuntime=false
GPGKey=$(base64 -w0 "$GNUPGHOME/public.gpg")
END
cat >"$site/index.html" <<'END'
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta http-equiv="refresh" content="0; url=https://github.com/ladysharkyshark/curiosa#install">
<title>Curiosa</title>
<p>Only the Flatpak's updates are here. <a href="https://github.com/ladysharkyshark/curiosa#install">Install Curiosa</a>.</p>
</html>
END
