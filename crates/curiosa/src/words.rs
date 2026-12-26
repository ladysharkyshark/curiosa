//! Words that only this app needs. The others are in the core.

pub use curiosa_core::words::{error, facts, time};
use curiosa_video::ErrorKind;

/// Explains why a video does not play.
pub fn playback(error: &curiosa_video::Error) -> String {
    let what = match error.kind() {
        ErrorKind::MissingPlugin => "A part of GStreamer is missing. Start Curiosa with `nix run`.",
        ErrorKind::NotWayland => "Videos only work on Wayland.",
        ErrorKind::Display => "The compositor can't show the video.",
        ErrorKind::NotFound | ErrorKind::Forbidden => {
            "The site didn't send the video. Its address may have expired, so try again."
        }
        ErrorKind::Read => "The connection to the video broke.",
        ErrorKind::Unsupported => "There is no decoder for this video. Try another quality.",
        ErrorKind::Decode => "The video is damaged. Try another quality.",
        _ => "The video stopped because of a problem.",
    };
    format!("{what}\n({error})")
}
