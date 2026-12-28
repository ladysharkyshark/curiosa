#!/usr/bin/env bash
# Lists the licenses of what Gradle doesn't know about, in the format of AboutLibraries, which shows them
# in the app: the Rust crates of the core and the plugins, the fonts and the icons. Run this after changing
# the Rust dependencies. With --check, only tells whether the list has the right crates.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Enter the flake's shell first, unless we are already in it.
if [[ -z ${CURIOSA_ANDROID_SHELL:-} ]]; then
    exec nix develop .#android --command ./android/licenses.sh "$@"
fi

list=android/app/src/main/res/raw/rust_libraries.json
# The folders of what is in the app, and what each is compiled for.
parts=(crates/curiosa-android:aarch64-linux-android)
for plugin in plugins/*; do
    parts+=("$plugin:wasm32-unknown-unknown")
done

if [[ ${1:-} == --check ]]; then
    used=$(for part in "${parts[@]}"; do
        cargo tree --quiet --locked --manifest-path "${part%:*}/Cargo.toml" --target "${part#*:}" \
            --edges normal,no-proc-macro --prefix none --format '{p}'
    done | sed -nE '/\(\//!s/^([^ ]+) v([^ ]+).*/\1 \2/p' | sort -u)
    # Crates that only run while compiling can also be in the list, which does no harm.
    listed=$(jq -r '.libraries[] | select(.artifactVersion) | "\(.name) \(.artifactVersion)"' "$list" | sort -u)
    missing=$(comm -23 <(echo "$used") <(echo "$listed"))
    if [[ -n $missing ]]; then
        echo "$list doesn't have these crates. Run ./android/licenses.sh and commit it." >&2
        echo "$missing" >&2
        exit 1
    fi
    exit
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for part in "${parts[@]}"; do
    folder=${part%:*}
    cargo about generate --locked --fail --manifest-path "$folder/Cargo.toml" --config about.toml \
        --format json >"$work/${folder##*/}.json"
done

# The crate `btls-sys` has another license than the C code inside it.
btls=$(cargo metadata --locked --format-version 1 | jq -r '.packages[] | select(.name == "btls-sys").manifest_path')

jq --slurp --rawfile sans crates/curiosa/fonts/OFL.txt --rawfile alegreya crates/curiosa/fonts/OFL-Alegreya.txt \
    --rawfile icons crates/curiosa/icons/LICENSE \
    --rawfile boringssl "${btls%/*}/deps/boringssl/LICENSE" '
    # The same text is only kept once, although many parts use it.
    [.[].licenses[]] | group_by([.id, .text]) | to_entries
    | map({ key: "\(.value[0].id)-\(.key)", id: .value[0].id, name: .value[0].name, text: .value[0].text,
        crates: [.value[].used_by[].crate] })
    | . as $licenses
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
            | . + [{
                uniqueId: "c:boringssl",
                name: "BoringSSL",
                description: "Encrypted connections",
                website: "https://boringssl.googlesource.com/boringssl",
                licenses: ["boringssl"]
            }, {
                uniqueId: "font:alegreya-sans",
                name: "Alegreya Sans",
                description: "The font of the app",
                website: "https://github.com/google/fonts/tree/main/ofl/alegreyasans",
                licenses: ["font-alegreya-sans"]
            }, {
                uniqueId: "font:alegreya",
                name: "Alegreya",
                description: "The font of the name of the app",
                website: "https://github.com/google/fonts/tree/main/ofl/alegreya",
                licenses: ["font-alegreya"]
            }, {
                uniqueId: "icons:material-symbols",
                name: "Material Symbols",
                description: "The icons of the app",
                website: "https://github.com/google/material-design-icons",
                licenses: ["material-symbols"]
            }]
        ),
        licenses: (
            [$licenses[] | { key, value: { name, spdxId: .id, content: .text } }]
            + [
                { key: "boringssl", value: {
                    name: "License of BoringSSL", spdxId: "Apache-2.0", content: $boringssl } },
                { key: "font-alegreya-sans", value: {
                    name: "SIL Open Font License 1.1", spdxId: "OFL-1.1", content: $sans } },
                { key: "font-alegreya", value: {
                    name: "SIL Open Font License 1.1", spdxId: "OFL-1.1", content: $alegreya } },
                { key: "material-symbols", value: {
                    name: "Apache License 2.0", spdxId: "Apache-2.0", content: $icons } }
            ]
            | from_entries
        )
    }' "$work"/*.json >"$work/list"
cp "$work/list" "$list"
