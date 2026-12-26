#!/usr/bin/env bash
# Finds a video, and lets GStreamer's own HTTP client play 10 seconds of it, without a window:
# ./check.sh pornhub|xhamster [search terms]
set -euo pipefail
cd "$(dirname "$0")"
url=$(cargo run --quiet -- "$@")
echo "$url" > "pages/$1.url"
status=0
timeout 10 gst-launch-1.0 playbin3 uri="$url" video-sink=fakevideosink audio-sink=fakeaudiosink \
    > "pages/$1.gst.log" 2>&1 || status=$?
tail -n 20 "pages/$1.gst.log"
# 124 is the timeout, so it was still playing.
[ "$status" = 124 ] && grep -q "PLAYING" "pages/$1.gst.log" && echo "GStreamer plays it" \
    || { echo "GStreamer does not play it (status $status)"; exit 1; }
