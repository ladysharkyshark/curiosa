#!/usr/bin/env bash
# Lists the licenses of what is inside the apps, which show them in their settings: the Rust crates, the C code in
# them, the fonts, the icons, and what the Flatpak brings along. Android's build adds what comes from Gradle.
# Run this after changing the Rust dependencies. With --check, only tells whether the lists have the right crates.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

# Enter the flake's shell first, unless we are already in it.
if ! command -v cargo-about >/dev/null; then
    exec nix develop .#ci --command ./licenses.sh "$@"
fi

apps=(linux android)
# Both in the format of AboutLibraries, which Android uses.
declare -A lists=(
    [linux]=crates/curiosa/licenses.json
    [android]=android/app/src/main/res/raw/rust_libraries.json
)
# The folder of each app, and what it is compiled for. Both contain the plugins too.
declare -A parts=(
    [linux]=crates/curiosa:x86_64-unknown-linux-gnu
    [android]=crates/curiosa-android:aarch64-linux-android
)
plugins=(plugins/*)
plugins=("${plugins[@]/%/:wasm32-unknown-unknown}")

if [[ ${1:-} == --check ]]; then
    for app in "${apps[@]}"; do
        list=${lists[$app]}
        used=$(for part in "${parts[$app]}" "${plugins[@]}"; do
            cargo tree --quiet --locked --manifest-path "${part%:*}/Cargo.toml" --target "${part#*:}" \
                --edges normal,no-proc-macro --prefix none --format '{p}'
        done | sed -nE '/\(\//!s/^([^ ]+) v([^ ]+).*/\1 \2/p' | sort -u)
        # Crates that only run while compiling can also be in the list, which does no harm.
        listed=$(jq -r '.libraries[] | select(.artifactVersion) | "\(.name) \(.artifactVersion)"' "$list" | sort -u)
        missing=$(comm -23 <(echo "$used") <(echo "$listed"))
        if [[ -n $missing ]]; then
            echo "$list doesn't have these crates. Run ./licenses.sh and commit it." >&2
            echo "$missing" >&2
            exit 1
        fi
    done
    exit
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work"/{plugins,linux,android}
# Reads one of the parts, and writes what it uses to a file.
read_licenses() {
    cargo about generate --locked --fail --manifest-path "${1%:*}/Cargo.toml" --config about.toml \
        --target "${1#*:}" --format json >"$2"
}
for app in "${apps[@]}"; do
    read_licenses "${parts[$app]}" "$work/$app/app.json"
done
for plugin in "${plugins[@]}"; do
    name=${plugin#*/}
    read_licenses "$plugin" "$work/plugins/${name%:*}.json"
done

# The crate `btls-sys` has another license than the C code inside it.
btls=$(cargo metadata --locked --format-version 1 | jq -r '.packages[] | select(.name == "btls-sys").manifest_path')

for app in "${apps[@]}"; do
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
        }' "$work/$app"/*.json "$work"/plugins/*.json >"$work/list"
    cp "$work/list" "${lists[$app]}"
done
