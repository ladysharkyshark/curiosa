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

- `waylandsink-clip.patch` takes the same lock as GStreamer's main branch. For 1.30 it has to be
  adjusted, not dropped with the race patch.
- To repeat the abort at the start of HLS, add `g_usleep (100000);` to
  `gst_adaptive_demux_scheduler_start_cb()`, after its log line "Starting streams' tasks". Without the
  patch, 100 of 100 runs crashed. With it, none did.
- GStreamer's rules ask people not to paste text from language models into its issues. Give the owner the
  facts, and let them write.

## HDR

It works in Weston with colour management, and a test checks that. niri 26.04 has no
`wp_color_manager_v1`, so HDR looks dark and pale there. gamescope doesn't offer the protocol to apps
either, according to its source.

## Checked on a real GPU

On a Radeon 780M with niri: hardware decoding and zero-copy for H.264 at 1080p and 4K, and AV1 at 1080p in
SDR and HDR.
