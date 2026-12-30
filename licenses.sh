#!/usr/bin/env bash
# Lists the licenses of what is inside an app, which shows them in its settings: the Rust crates, the C code in them,
# the fonts, the icons, and what the Flatpak brings along. Android's build adds what comes from Gradle.
#
# The builds of the apps run this, so nobody has to keep a list up to date: `./licenses.sh linux FILE`, or `android`.
# The file has the format of AboutLibraries. It stops at a license that isn't in deny.toml.
set -euo pipefail
app=$1
file=$(realpath -m "$2")
cd "$(dirname "${BASH_SOURCE[0]}")"

# Enter the flake's shell first, unless its tools are already here.
if ! command -v cargo-about >/dev/null; then
    exec nix develop .#ci --command ./licenses.sh "$app" "$file"
fi

# The folders of what is in the app, and what each is compiled for.
case $app in
    linux) parts=(crates/curiosa:x86_64-unknown-linux-gnu) ;;
    android) parts=(crates/curiosa-android:aarch64-linux-android) ;;
    *) echo "Which app? linux or android" >&2 && exit 1 ;;
esac
for plugin in plugins/*; do
    parts+=("$plugin:wasm32-unknown-unknown")
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
{
    # The first that fits wins, for crates that offer a choice.
    sed -n '/^allow = \[/,/^]/p' deny.toml | sed 's/^allow/accepted/'
    echo 'ignore-build-dependencies = true'
    echo 'ignore-dev-dependencies = true'
    echo 'private = { ignore = true }'
} >"$work/about.toml"

# Everything after it works without internet, so the result is the same everywhere.
cargo fetch --quiet --locked
mkdir "$work/parts"
for part in "${parts[@]}"; do
    folder=${part%:*}
    cargo about generate --offline --locked --fail --manifest-path "$folder/Cargo.toml" --config "$work/about.toml" \
        --target "${part#*:}" --format json >"$work/parts/${folder##*/}.json"
done

# The crate `btls-sys` has another license than the C code inside it.
btls=$(cargo metadata --offline --locked --format-version 1 |
    jq -r '.packages[] | select(.name == "btls-sys").manifest_path')

jq --slurp --arg app "$app" \
    --rawfile sans crates/curiosa/fonts/OFL.txt --rawfile alegreya crates/curiosa/fonts/OFL-Alegreya.txt \
    --rawfile icons crates/curiosa/icons/LICENSE --rawfile lgpl flatpak/LGPL-2.1.txt \
    --rawfile boringssl "${btls%/*}/deps/boringssl/LICENSE" '
    # The same text is only kept once, although many parts use it.
    [.[].licenses[]] | group_by([.id, .text]) | to_entries
    | map({ key: "\(.value[0].id)-\(.key)", id: .value[0].id, name: .value[0].name, text: .value[0].text,
        crates: [.value[].used_by[].crate] })
    | . as $licenses
    # What Cargo does not know about.
    | [{
        uniqueId: "c:boringssl",
        name: "BoringSSL",
        description: "Encrypted connections",
        website: "https://boringssl.googlesource.com/boringssl",
        license: { name: "License of BoringSSL", spdxId: "Apache-2.0", content: $boringssl }
    }, {
        uniqueId: "c:sqlite",
        name: "SQLite",
        description: "The database of the library",
        website: "https://sqlite.org",
        license: { name: "Public domain", spdxId: "blessing", content: (
            "The author disclaims copyright to this source code. In place of a legal notice, here is a blessing:\n\n"
            + "May you do good and not evil.\n"
            + "May you find forgiveness for yourself and forgive others.\n"
            + "May you share freely, never taking more than you give.\n"
        ) }
    }, {
        uniqueId: "font:alegreya-sans",
        name: "Alegreya Sans",
        description: "The font of the app",
        website: "https://github.com/google/fonts/tree/main/ofl/alegreyasans",
        license: { name: "SIL Open Font License 1.1", spdxId: "OFL-1.1", content: $sans }
    }, {
        uniqueId: "font:alegreya",
        name: "Alegreya",
        description: "The font of the name of the app",
        website: "https://github.com/google/fonts/tree/main/ofl/alegreya",
        license: { name: "SIL Open Font License 1.1", spdxId: "OFL-1.1", content: $alegreya }
    }, {
        uniqueId: "icons:material-symbols",
        name: "Material Symbols",
        description: "The icons of the app",
        website: "https://github.com/google/material-design-icons",
        license: { name: "Apache License 2.0", spdxId: "Apache-2.0", content: $icons }
    }, (select($app == "linux") | {
        uniqueId: "c:gstreamer",
        name: "GStreamer",
        description: "Plays videos. The Flatpak brings some of its plugins, with the changes in the folder nix of Curiosa",
        website: "https://gitlab.freedesktop.org/gstreamer/gstreamer",
        license: {
            name: "GNU Lesser General Public License 2.1 or later", spdxId: "LGPL-2.1-or-later", content: $lgpl }
    })] as $others
    | {
        libraries: (
            [$licenses[] | .key as $key | .crates[] | {
                uniqueId: "crate:\(.name)@\(.version)",
                artifactVersion: .version,
                name,
                description,
                website: (.repository // .homepage),
                licenses: [$key]
            }]
            | group_by([.name, .artifactVersion])
            | map(.[0] + { licenses: (map(.licenses[]) | unique) })
            | . + [$others[] | .licenses = [.uniqueId] | del(.license)]
        ),
        licenses: (
            [$licenses[] | { key, value: { name, spdxId: .id, content: .text } }]
            + [$others[] | { key: .uniqueId, value: .license }]
            | from_entries
        )
    }
    | if any(.licenses[]; .content | length < 100) then error("a license has no text") end
    ' "$work/parts"/*.json >"$work/list"
mkdir -p "$(dirname "$file")"
cp "$work/list" "$file"
