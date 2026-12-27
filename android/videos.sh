#!/usr/bin/env bash
# Makes the videos that the app plays to measure the phone, into the folder that it gets. Gradle calls it.
#
# They are moving test pictures with noise, which is hard to decode, and a tone. The formats are those of the
# sites: AV1 in `.mp4` parts, and H.264 in `.ts` parts.
set -euo pipefail
out=$1
seconds=8
rm -rf "$out"

# name, size, bitrate, and what goes to the encoder.
make() {
    local name=$1 size=$2 rate=$3
    shift 3
    mkdir -p "$out/$name"
    ffmpeg -nostdin -loglevel error \
        -f lavfi -i "testsrc2=size=$size:rate=30,noise=alls=12:allf=t,format=yuv420p" \
        -f lavfi -i "sine=frequency=330:sample_rate=48000" -t "$seconds" \
        -c:v "$@" -b:v "$rate" -g 60 -c:a aac -b:a 96k \
        -f hls -hls_time 2 -hls_playlist_type vod "${parts[@]}" "$out/$name/index.m3u8"
}

parts=(-hls_segment_type fmp4 -hls_fmp4_init_filename init.mp4)
make av1-1080 1920x1080 4M libsvtav1 -preset 10
make av1-2160 3840x2160 12M libsvtav1 -preset 11
parts=(-hls_segment_type mpegts)
make h264-480 854x480 1M libx264 -preset veryfast -profile:v main
make h264-1080 1920x1080 5M libx264 -preset veryfast -profile:v high
