#!/usr/bin/env bash
# Makes the videos of the made-up sites, into the folder that it gets. Gradle calls it.
#
# They come slowly closer to a flower, with noise, which is hard to decode, and a tone. The formats are those
# of the sites: AV1 in `.mp4` parts, and H.264 in `.ts` parts.
set -euo pipefail
out=$1
pictures=$(dirname "${BASH_SOURCE[0]}")/../crates/curiosa-made-up/pictures
seconds=20
rm -rf "$out"

# name, picture, size, bitrate, and what goes to the encoder.
make() {
    local name=$1 picture=$2 size=$3 rate=$4
    shift 4
    mkdir -p "$out/$name"
    ffmpeg -nostdin -loglevel error \
        -i "$pictures/$picture.jpg" \
        -f lavfi -i "sine=frequency=330:sample_rate=48000" -t "$seconds" \
        -vf "zoompan=z=1+on/6000:x=(iw-iw/zoom)/2:y=(ih-ih/zoom)/2:d=$((seconds * 30)):s=$size:fps=30,noise=alls=4:allf=t,format=yuv420p" \
        -c:v "$@" -b:v "$rate" -g 60 -c:a aac -b:a 96k \
        -f hls -hls_time 2 -hls_playlist_type vod "${parts[@]}" "$out/$name/index.m3u8"
}

parts=(-hls_segment_type fmp4 -hls_fmp4_init_filename init.mp4)
make av1-1080 video 1920x1080 4M libsvtav1 -preset 10
parts=(-hls_segment_type mpegts)
make h264-480 video 854x480 1M libx264 -preset veryfast -profile:v main
seconds=5
make short short-0 720x1280 1M libx264 -preset veryfast -profile:v main
