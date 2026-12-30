# curiosa-video

Video for [Iced](https://iced.rs) on Wayland, without copying frames.

GStreamer decodes into GPU memory and hands the frames to the compositor, which shows them on a
surface beneath the window. The widget cuts a transparent hole into the window where the video goes,
so everything that is drawn after it appears on top of the video.

It plays files, HTTP and HLS, with seeking, speed, volume, and subtitles from the video or a separate
file.

## Using it

```rust,no_run
use curiosa_video::{Element, Event, Video, video};
use iced::{Color, Subscription, Theme, theme, window};

struct App {
    video: Video,
}

#[derive(Debug, Clone)]
enum Message {
    Video(Event),
}

impl App {
    fn new() -> Self {
        let video = Video::new("https://example.com/video.mp4").expect("GStreamer is installed");
        video.play();
        Self { video }
    }

    fn update(&mut self, Message::Video(event): Message) {
        if let Event::Error(error) = event {
            eprintln!("{error}");
        }
    }

    // `Element` from this crate uses its renderer, which places the videos.
    fn view(&self) -> Element<'_, Message> {
        video(&self.video).into()
    }

    fn subscription(&self) -> Subscription<Message> {
        self.video.events().map(Message::Video)
    }
}

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .subscription(App::subscription)
        // Both are needed, because the video is beneath the window.
        .window(window::Settings { transparent: true, ..Default::default() })
        .style(|_, theme: &Theme| theme::Style {
            background_color: Color::TRANSPARENT,
            ..theme::default(theme)
        })
        .run()
}
```

- Every view of the app has to use this crate's `Renderer`. Its `Element` does that. It draws like
  Iced's own `wgpu` renderer.
- The background of the app is transparent, so give the parts around the video an opaque one, for
  example with a `container`.
- If the app sets a `scale_factor` in Iced, give the same number to `VideoView::app_scale`.
- The screen stays on while a visible video plays, if the compositor supports `zwp_idle_inhibit_v1`.
- If the app uses Iced's `canvas`, `image` or `svg` features, turn on the features with the same names
  here.

[`examples/player.rs`](https://github.com/ladysharkyshark/curiosa/blob/master/crates/curiosa-video/examples/player.rs)
is a small player with controls on top of the video.

On compositors that misinterpret BT.709 NV12 buffers, opt in with
`Video::builder(uri).rgb_for_bt709(true).build()`. The library looks for a VA-API converter and an
RGB DMA-BUF format that the compositor accepts. This uses more GPU time. The example player
enables it with `CURIOSA_RGB_FOR_BT709=1`. `color_support()` tells whether the compositor needs it.

Many videos don't say which colors they use. `bt709_for_untagged_hd(true)` takes those in HD for BT.709. That is
a guess, so it is off by default.

## What has to be installed

GStreamer with these plugins. The names of the packages differ between distributions, and it is tested
with version 1.28.9.

| Plugins | For |
|---|---|
| gst-plugins-base | Everything |
| gst-plugins-good | MP4, Matroska, WebM and HTTP, and the pitch of voices at other speeds |
| gst-plugins-bad | Showing the video (`waylandsink`), HLS, and hardware decoding with VA-API |
| gst-libav | Decoding on the CPU |

`Video::memory` tells where the frames are. `Memory::DmaBuf` means that they stay on the GPU. If it
is `Memory::System`, there is usually no hardware decoder for the video, and the frames are copied.

### The patched GStreamer

It works with an ordinary GStreamer, but three things are worse, up to and including 1.28.9:

| | With the patches | Without them |
|---|---|---|
| A video partly outside the window, for example in a scrolled page | It is cut off at the edge of the window | It shrinks to fit into the part that is inside |
| Closing a video | Works | Very rarely crashes the app, because of a race in GStreamer |
| HLS from sites that end every part with an empty packet | Works | H.264 loses key frames, so the picture is broken for a moment |

All patches are in [`nix/`](https://github.com/ladysharkyshark/curiosa/tree/master/nix), for the
sources of gst-plugins-bad 1.28.9. The
[`flake.nix`](https://github.com/ladysharkyshark/curiosa/blob/master/flake.nix) next to it builds only
`waylandsink` and `tsdemux` with them, and puts them before the ordinary ones. GStreamer has fixed the
crash and HLS itself for 1.30, but has nothing yet that replaces the first patch.

This tells whether the first and the last patch are there. The crate checks both by itself:

```sh
gst-inspect-1.0 waylandsink | grep render-clip
gst-inspect-1.0 tsdemux | grep ignore-continuity-counter
```

## Limits

- It needs Wayland, and Iced's `wgpu` renderer. There is no fallback for X11 or other systems: the
  video then fails with `ErrorKind::NotWayland`.
- The video is a plain rectangle without rounded corners or opacity, and nothing drawn before it is
  visible beneath it.
- A video can only be in one place at a time.
- Subtitles have one plain style. An app can draw them itself, with `VideoView::draw_subtitles` and
  `Video::subtitle`. Subtitles that are pictures, as on DVDs, are not shown.
- HDR videos only have the right colors if the compositor supports `wp_color_manager_v1`, as Weston
  does. Without it, as in niri 26.04, they look dark and pale.
- With HLS and DASH, only some HTTP headers reach every request. See `VideoBuilder::header`.

It is tested in Weston and niri, and with hardware decoding on an AMD GPU.

## Unsafe code

All of it is in one module, `wayland.rs`, which explains why it is sound. GStreamer and Iced share one
connection to the compositor, and the module makes sure that it stays open for as long as either uses
it.

## License

Apache-2.0
