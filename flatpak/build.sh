#!/usr/bin/env bash
# Builds the Flatpak, and puts it into the file that is named: `flatpak/build.sh curiosa.flatpak`.
# It needs `flatpak` and `flatpak-builder`. docs/flatpak.md has the rest.
set -euo pipefail
file=$(realpath -m "$1")
cd "$(dirname "${BASH_SOURCE[0]}")"
id=io.github.ladysharkyshark.curiosa
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

# A folder of its own, so that nothing gets between someone's other Flatpaks.
export FLATPAK_USER_DIR=${FLATPAK_USER_DIR:-$HOME/.cache/curiosa-flatpak}
mkdir -p "$FLATPAK_USER_DIR"
flatpak remote-add --user --if-not-exists flathub "$flathub"
flatpak-builder --user --install-deps-from=flathub --install --force-clean --repo=repo build "$id.yml"

# Without our patches, videos lose frames, and leave the window when someone scrolls.
inspect() { flatpak run --user --devel --unshare=network --command=gst-inspect-1.0 "$id" "$1"; }
check() {
    if ! grep -q -- "$2" <<<"$(inspect "$1")"; then
        echo "The Flatpak's $1 has no $2." >&2
        exit 1
    fi
}
check waylandsink render-clip
check tsdemux ignore-continuity-counter
check hlsdemux2 /app/lib/gstreamer-1.0

version=$(../release/version.sh)
if ! grep -q "Version: $version$" <<<"$(LC_ALL=C flatpak info --user "$id")"; then
    echo "The Flatpak doesn't say that it is version $version." >&2
    exit 1
fi

flatpak build-bundle --runtime-repo="$flathub" repo "$file" "$id"
