# Traps in GStreamer, Wayland and the compositors

What was learned while building `curiosa-video`. [Its README](../crates/curiosa-video/README.md) explains
how to use it, and `wayland.rs` why its `unsafe` code is sound. Unless it says otherwise, this is about
GStreamer 1.28.9, Weston 16.0.0 and niri 26.04.

## Rules

- Apps have to use `curiosa_video::Renderer`. It exists because only a compositor of Iced gets a clone of
  Iced's Wayland display that keeps the connection open. Without it, GStreamer used freed memory when the
  compositor died.
- Don't make our surface synchronized (`set_sync`) for a while, for example during a resize. GStreamer's
  frame callback is lost then, and the video stays black.
- Don't use the property `suburi` of `playbin3`. If the file is missing, it deadlocks. The crate reads
  subtitles in a pipeline of its own.
- Don't crop with GStreamer's `videocrop` in front of `waylandsink`. Changing the crop during playback made
  Weston close the connection, which the whole app shares, in 7 of 7 runs.
- Test moving videos in niri and in Weston. niri only moves a subsurface when that surface commits too.
- Weston's kiosk shell crashes with more than one window. Tests with several windows use the desktop shell.
- Start a pipeline with `playbin3` or `uridecodebin3` with `set_state` in `player.rs`, not with GStreamer's
  own. `uridecodebin3` starts its source before its `decodebin3` accepts data. If the file is read faster
  than that, the data is lost, and the video loads forever without an error. It is GStreamer's
  [issue 5450](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/issues/5450), and
  [merge request 13156](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/merge_requests/13156) has the
  same fix. It isn't in a release yet.
- An "end of stream" message can be from before the last seek. If the sound ends after the picture, and someone
  seeks in that moment, the pipeline keeps the message until it plays again. So `player.rs` also asks the
  sink's pad whether the picture is at its end.
- Much logging (`GST_DEBUG=5`) can hide races in GStreamer. What helped was the same thing hundreds of times
  in a row, thread dumps with `gdb`, and GStreamer's ring buffer logger with few categories. The tests
  `slow_start` and `replay` use a tracer that holds up a thread at the right place, so a race happens every
  time.
- A joined playlist is a `data:` address, so there is no HTTP source that tells the HLS element which
  headers to send. `announce_from` in `player.rs` does. Some of PornHub's servers refuse requests
  without a `User-Agent`.

## Our patches

| Patch in `nix` | Why | Until |
|---|---|---|
| `waylandsink-race.patch` | Closing a video crashed rarely, around `commit_callback` | GStreamer 1.30 |
| `waylandsink-clip.patch` | Adds `render-clip`, which cuts off a video at the edge of the window | Nothing in GStreamer replaces it yet |
| `tsdemux-continuity.patch` | Adds `ignore-continuity-counter`. Without it, HLS of both sites loses key frames | GStreamer 1.30 |
| `hls-start-race.patch` | The app aborted rarely when an HLS video started. It is GStreamer's [merge request 13604](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/merge_requests/13604), for [issue 5551](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/issues/5551) | A release has it |
| `tsdemux-section.patch`, `hls-transfer-error.patch` | Used memory after it was freed. The Flatpak doesn't need them | Nixpkgs has GStreamer 1.28.10 |

- `waylandsink-clip.patch` takes the same lock as GStreamer's main branch. For 1.30 it has to be
  adjusted, not dropped with the race patch.
- To repeat the abort at the start of HLS, add `g_usleep (100000);` to
  `gst_adaptive_demux_scheduler_start_cb()`, after its log line "Starting streams' tasks". Without the
  patch, 100 of 100 runs crashed. With it, none did.
- GStreamer's rules ask people not to paste text from language models into its issues. Give the owner the
  facts, and let them write.

## HDR

It works in Weston with color management, and a test checks that. niri 26.04 has no
`wp_color_manager_v1`, so HDR looks dark and pale there. gamescope doesn't offer the protocol to apps
either, according to its source.

## Checked on a real GPU

On a Radeon 780M with niri: hardware decoding and zero-copy for H.264 at 1080p and 4K, and AV1 at 1080p in
SDR and HDR.

This also works without a window on someone's desktop: sway with `WLR_BACKENDS=headless` and `WLR_RENDERER=gles2`
uses the real GPU and takes its DMABufs, and niri can run as a window in it. `wf-recorder` records there without
PipeWire. Compare the frames with a script, because rare wrong frames are easy to miss. On 2026-12-29 this
found no dropped frames, and slightly wrong colors
([#59](https://github.com/ladysharkyshark/curiosa/issues/59)). It says nothing about HDR, or about a real screen
with its refresh rate.
