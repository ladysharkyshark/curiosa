#!/usr/bin/env bash
# Prints the version of the apps. With "notes", prints what CHANGELOG.md says about that version instead,
# and fails if it says nothing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

version=$(sed -n '/^\[workspace\.package\]$/,/^\[/s/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)"$/\1/p' Cargo.toml)
if [[ -z $version ]]; then
    echo "Cargo.toml has no version like 1.2.3 below [workspace.package]." >&2
    exit 1
fi

if [[ ${1:-} != notes ]]; then
    echo "$version"
    exit
fi

# Everything from the heading of this version to the next heading, without empty lines around it.
notes=$(awk -v heading="## $version" '/^## / { ours = $0 == heading; next } ours' CHANGELOG.md | sed '/./,$!d')
if [[ -z $notes ]]; then
    echo "CHANGELOG.md has nothing below \"## $version\"." >&2
    exit 1
fi
echo "$notes"
