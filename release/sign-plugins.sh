#!/usr/bin/env bash
# Signs new plugins, and puts them into a checkout of our plugin repo: release/sign-plugins.sh UNSIGNED REPO
#
# UNSIGNED is what `publish --unsigned` made. The secret key of minisign comes from PLUGIN_KEY, without a
# password. release/share-plugin-key.sh gives it to GitHub.
#
# Only uses minisign and the shell, because everything that runs here could take the key.
set -euo pipefail
unsigned=$1
repo=$2

if [[ -z ${PLUGIN_KEY:-} ]]; then
    echo "There is no key to sign with. docs/plugin-repos.md says how GitHub gets it." >&2
    exit 1
fi
# The one that the app expects. Only tests have another one.
public=${PLUGIN_PUBLIC_KEY:-$(sed -n 's/^pub const OWN_KEY: &str = "\(.*\)";$/\1/p' \
    "$(dirname "${BASH_SOURCE[0]}")/../crates/curiosa-core/src/repo.rs")}

plugins=()
for path in "$unsigned"/*; do
    file=${path##*/}
    if [[ $file == index.json ]]; then
        continue
    elif [[ ! -f $path || -L $path || ! $file =~ ^[a-z0-9-]{1,32}-[0-9]+\.wasm$ ]]; then
        echo "$file is neither a plugin nor the index, so nothing was signed." >&2
        exit 1
    elif [[ -e $repo/$file ]] && ! cmp -s "$path" "$repo/$file"; then
        echo "$file is published already, and published files never change." >&2
        exit 1
    fi
    plugins+=("$file")
done
if [[ ${#plugins[@]} == 0 || ! -f $unsigned/index.json ]]; then
    echo "$unsigned has no plugins, or no index.json." >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
    umask 077
    printf '%s\n' "$PLUGIN_KEY" >"$work/key"
)
unset PLUGIN_KEY
for file in "${plugins[@]}"; do
    cp "$unsigned/$file" "$work/$file"
    minisign -S -W -s "$work/key" -x "$work/$file.minisig" -m "$work/$file" >/dev/null
    # The app refuses other keys, and nobody could replace the published file.
    if ! minisign -V -q -P "$public" -x "$work/$file.minisig" -m "$work/$file"; then
        echo "$file is signed with another key than the app expects, so nothing was changed." >&2
        exit 1
    fi
done
for file in "${plugins[@]}"; do
    cp "$work/$file" "$work/$file.minisig" "$repo/"
    echo "Signed $file."
done
# Last, so that it never lists something that isn't there.
cp "$unsigned/index.json" "$repo/"
