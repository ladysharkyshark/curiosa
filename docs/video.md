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

## Delayed pictures in headless Weston

Weston 16 uses `CLOCK_MONOTONIC_RAW` for presentation on its headless output. With Mesa 26.3.3,
the Vulkan driver [converts presentation feedback](https://gitlab.freedesktop.org/mesa/mesa/-/blob/mesa-26.3.3/src/vulkan/wsi/wsi_common_wayland.c#L3130)
to `CLOCK_MONOTONIC` and sends the next FIFO target back without converting it to
[Weston's clock](https://wayland.app/protocols/commit-timing-v1#wp_commit_timer_v1:request:set_timestamp).
When the first clock lags by several seconds, the black loading picture can cover a whole HLS
segment even as GStreamer keeps sending frames underneath it. The headless tests print the
difference between the clocks because it varies by machine and over time.

For [#68](https://github.com/ladysharkyshark/curiosa/issues/68), only test apps running directly
in Weston set `MESA_VK_WSI_DEBUG=nowlts`. This keeps FIFO but skips the timestamps. To check
whether a newer Mesa still needs it, remove that setting and run the `joined_hls` tests with
`WAYLAND_DEBUG=client` when the clocks differ. The first `wp_commit_timer_v1.set_timestamp`
should be about one refresh after the first presentation feedback, even then.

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

### SDR colors in DMA-BUF

A generated 720p H.264 clip had BT.709 primaries, transfer and matrix, with limited range. FFmpeg
decoded its red, green and blue bars to `(254, 0, 0)`, `(0, 254, 0)` and `(0, 0, 254)`. GStreamer
negotiated NV12 DMA-BUF with `colorimetry=bt709` at `waylandsink`.

| Compositor | Color representation | Red, green and blue in the screen capture |
|---|---|---|
| niri 26.04 | No `wp_color_representation_manager_v1` | `(234, 0, 2)`, `(20, 255, 9)`, `(3, 0, 245)` |
| sway 1.12 with GLES2 | Advertises the protocol and offers identity/full range only | `(234, 0, 2)`, `(20, 255, 9)`, `(3, 0, 245)` |
| sway 1.12 with Vulkan | Offers BT.709 limited range and receives `set_coefficients_and_range(2, 2)` | `(255, 2, 0)`, `(0, 255, 3)`, `(2, 1, 255)` |

mpv 0.42 with `--hwdec=vaapi --vo=dmabuf-wayland` gave the same wrong pixels in niri and in
sway with GLES2. A compositor needs to accept BT.709 limited range to show the unchanged decoded
buffers correctly. Advertising the protocol alone is insufficient.

Converting the frames in VA-API also works in niri. Put
`vapostproc ! video/x-raw(memory:VAMemory),format=RGBA ! vapostproc ! video/x-raw(memory:DMABuf),format=DMA_DRM`
between the hardware decoder and `waylandsink`. On the test GPU this sent AR24 DMA-BUF and gave
`(255, 1, 0)`, `(0, 255, 1)` and `(1, 0, 255)`. One `vapostproc` gave the same pixels when its
output caps named the AR24 DMA-BUF format with the modifier advertised by the driver and the
compositor. Plain `AR24` requests a linear buffer.

The conversion adds work even though the frames stay in GPU memory. In headless niri at 60 fps,
two four-second samples of direct playback and the single-stage conversion gave these fractions
of elapsed time on each engine, from the DRM counters:

| Video | Pipeline | Player compute | niri graphics |
|---|---|---|---|
| 1080p | NV12 DMA-BUF | No activity reported | 1.4% |
| 1080p | RGB DMA-BUF | 6.2–6.3% | 7.6–7.8% |
| 4K | NV12 DMA-BUF | No activity reported | 3.6–3.7% |
| 4K | RGB DMA-BUF | 29–30% | 28.7% |

With two stages, the player's 4K compute time was 49%. These runs used generated bars at a fixed
size. They measured engine time, without measuring power or counting dropped frames. All captures
and measurements came from headless compositors.

Library callers can opt in per video with `VideoBuilder::rgb_for_bt709(true)`. It switches BT.709 in NV12
DMA-BUF to a single VA-API RGB conversion when the frame is within the processor's limits and the processor
and sink agree on both the NV12 input and RGB output formats and modifiers. This lets the sink still accept
the frame if conversion is skipped. The example player enables the option with `CURIOSA_RGB_FOR_BT709=1`.

If the compositor lists BT.709 limited range in `supported_coefficients_and_ranges`, the library never
converts. `color_support()` tells an app which of these it is. sway with GLES2 has the protocol, but doesn't
list BT.709. Hyprland, KWin and Mutter list it, according to their sources; KWin and sway with Vulkan were also
asked.

**Most videos have no tags.** Of 20 videos from four sites, 11 had none, 3 only had the matrix (`0:3:0:0` or
`2:3:0:0` in GStreamer), and 4 were fully tagged as BT.709 limited range. So `bt709_caps` in `color.rs`
completes the tags before the conversion, and before the sink if the compositor knows BT.709, if the matrix is BT.709. For videos without any tags, callers can set
`bt709_for_untagged_hd(true)`, as the app does: then those at least 1280 wide or more than 576 high count as
BT.709, as in mpv. That is a guess, because nobody checked how those videos were made. But niri guesses too, and takes
all of them for BT.601.

Checked on a Radeon 780M in headless niri with bars at 720p, 854×480 and 480×854, in limited and full range: with the
conversion, all BT.709 clips were within 1 of the right colors, and one with BT.601 stayed as it was. In sway with
Vulkan, clips without tags had the same wrong colors as in niri before that, because `waylandsink` tells the
compositor nothing then. Now it does, and they are right there. KWin 6.8.4 takes untagged video for BT.709, so HD was right
before, too. Small untagged video with BT.601 is wrong in KWin. That stays, because many small videos may be copies of
HD ones, and use BT.709.

### The setting in the app

"Correct video colors" is on from the start, and only shows if the compositor doesn't list BT.709 and the GPU
can convert. It can pause in power saving mode, which `power-profiles-daemon` tells, and on battery, which the
kernel tells in `/sys/class/power_supply`.

On a Radeon 780M at 60 fps, the conversion raised the player's compute time from 0 to 5% at 1080p and to 20%
at 4K, and niri's graphics time from 7 to 8% and from 9 to 17%. A laptop on battery drew 0.4 W more at 1080p and
0.7 W more at 4K in the median of 6 pairs of runs, but single pairs differed by -1 to +2 W, so the real cost
isn't known.
