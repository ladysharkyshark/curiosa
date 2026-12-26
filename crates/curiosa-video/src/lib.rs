//! Video for [Iced](https://iced.rs) on Wayland, without copying frames.
//!
//! GStreamer decodes into GPU memory and hands the frames to the compositor, which shows them on a
//! surface beneath the window. The widget cuts a transparent hole into the window where the video
//! goes, so everything drawn after it appears on top of the video.
//!
//! # Using it
//!
//! - Use [`Renderer`] as the renderer of the app. It draws like Iced's own, and places the videos.
//! - Open the window with `transparent: true`, and give the app a transparent background colour in
//!   its `style`. Paint opaque backgrounds with containers instead.
//! - Create a [`Video`], call [`Video::play`], and put [`video()`] in the view.
//! - Listen to [`Video::events`].
//!
//! `examples/player.rs` is a small app that does all of this.
//!
//! # Limits
//!
//! - It needs Wayland, and Iced's `wgpu` renderer.
//! - The video is a plain rectangle without rounded corners or opacity, and nothing drawn before it
//!   is visible beneath it.
//! - The part of a video that is outside the window is only cut off with the patched `waylandsink`
//!   from `flake.nix`. With any other, the video shrinks to the part that is inside.
//! - Subtitles have one plain style. Subtitles that are pictures, as on DVDs, are not shown.
//! - HDR videos only have the right colours if the compositor supports `wp_color_manager_v1`, as
//!   Weston does. Without it, as in niri 26.04, they look dark and pale.
//! - Before version 1.30, closing a video can crash GStreamer. That is very rare. `flake.nix` has a
//!   fix for older versions.

mod hole;
mod player;
mod renderer;
mod subtitles;
mod wayland;
mod widget;

pub use player::{Error, ErrorKind, Event, Memory, State, Video};
pub use renderer::{Compositor, Renderer, Surface};
pub use subtitles::SubtitleTrack;
pub use widget::{VideoView, video};

/// An Iced element that can contain videos.
pub type Element<'a, Message, Theme = iced::Theme> = iced::Element<'a, Message, Theme, Renderer>;
