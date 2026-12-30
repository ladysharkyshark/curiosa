#![doc = include_str!("../README.md")]

mod color;
mod hole;
mod player;
mod renderer;
mod subtitles;
mod wayland;
mod widget;

pub use color::{ColorSupport, color_support};
pub use player::{Error, ErrorKind, Event, Memory, State, Video, VideoBuilder};
pub use renderer::{Compositor, Renderer, Surface};
pub use subtitles::SubtitleTrack;
pub use widget::{VideoView, video};

/// An Iced element that can contain videos.
pub type Element<'a, Message, Theme = iced::Theme> = iced::Element<'a, Message, Theme, Renderer>;
