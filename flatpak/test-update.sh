#!/usr/bin/env bash
# Tries what people do with a release: install it from our site and update it, and the same from the file.
#
#     flatpak/test-update.sh curiosa.flatpak
#
# The keys are thrown away, and the site is on this computer. It takes the runtime that build.sh installed. The app
# itself must not be installed there any more.
set -euo pipefail
bundle=$(realpath "$1")
cd "$(dirname "$0")/.."
id=io.github.ladysharkyshark.curiosa
ref=app/$id/x86_64/master
export FLATPAK_USER_DIR=${FLATPAK_USER_DIR:-$HOME/.cache/curiosa-flatpak}
port=8765
export FLATPAK_SITE=http://127.0.0.1:$port

work=$(mktemp -d)
server=
trap '[[ -z $server ]] || kill "$server"; rm -rf "$work"' EXIT

# Makes a key, and signs with it: KEY BUNDLE NAME
sign() {
    local home=$work/key-$1
    if [[ ! -d $home ]]; then
        mkdir -m 700 "$home"
        gpg --homedir "$home" --batch --quiet --passphrase '' --quick-generate-key "$1" rsa4096 sign never
    fi
    FLATPAK_FINGERPRINT=$(gpg --homedir "$home" --batch --list-secret-keys --with-colons |
        awk -F: '$1 == "fpr" { print $10; exit }')
    FLATPAK_KEY=$(gpg --homedir "$home" --batch --armor --export-secret-keys)
    gpgconf --homedir "$home" --kill all
    FLATPAK_FINGERPRINT=$FLATPAK_FINGERPRINT FLATPAK_KEY=$FLATPAK_KEY \
        release/sign-flatpak.sh "$2" "$work/$3.flatpak" "$work/$3"
}
serve() { ln -sfn "$work/$1" "$work/site"; }
installed() { flatpak info --user --show-commit "$id"; }
published() { ostree rev-parse --repo="$work/$1/repo" "$ref"; }
expect() {
    if [[ $(installed) != "$(published "$1")" ]]; then
        echo "$2" >&2
        exit 1
    fi
    echo "OK: $3"
}
update() { flatpak update --user --assumeyes --noninteractive "$id"; }
remove() { flatpak uninstall --user --assumeyes --noninteractive "$id"; }

# The same app again, as a newer version.
ostree init --repo="$work/next" --mode=archive
flatpak build-import-bundle "$work/next" "$bundle"
flatpak build-commit-from --force --timestamp=NOW --src-ref="$ref" "$work/next" "$ref"
flatpak build-bundle "$work/next" "$work/next.flatpak" "$id"

sign ours "$bundle" old
sign ours "$work/next.flatpak" new
sign other "$work/next.flatpak" forged

serve old
python3 -m http.server --bind 127.0.0.1 --directory "$work/site" "$port" 2>/dev/null &
server=$!
for _ in {1..50}; do
    curl --silent --fail --output "$work/ref" "$FLATPAK_SITE/curiosa.flatpakref" && break
    sleep 0.1
done

if installed >/dev/null 2>&1; then
    echo "Curiosa is installed in $FLATPAK_USER_DIR already. Remove it there first." >&2
    exit 1
fi

flatpak install --user --assumeyes --noninteractive --from "$FLATPAK_SITE/curiosa.flatpakref"
expect old "The site installed something else." "installed from the site"
serve forged
update || true
expect old "It took an update with another key." "refused an update with another key"
serve new
update
expect new "It didn't update." "updated from the site"
remove

serve old
flatpak install --user --assumeyes --noninteractive "$work/old.flatpak"
expect old "The file installed something else." "installed from the file"
serve forged
update || true
expect old "It took an update with another key." "refused an update with another key"
serve new
update
expect new "It didn't update." "updated after installing the file"
remove
