#!/usr/bin/env bash
# Finds a video, and plays it in the demo of curiosa-video, in a window:
# ./play.sh pornhub|xhamster [search terms]
set -euo pipefail
cd "$(dirname "$0")"
# First, because the addresses expire.
cargo build --release --manifest-path ../../Cargo.toml -p curiosa-video --example player
found=$(cargo run --quiet -- "$@")
{ read -r url; read -r referer; } <<< "$found"
REFERER="$referer" cargo run --release --manifest-path ../../Cargo.toml -p curiosa-video \
    --example player -- "$url"
