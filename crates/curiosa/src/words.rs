//! Words that only this app needs. The others are in the core.

use curiosa_core::types::Timestamp;

pub use curiosa_core::words::{
    FEW_SIGNALS, HIDDEN_AI_CREATOR, HIDDEN_AI_VIDEO, NO_RECOMMENDATIONS, NOT_INTERESTED, about,
    ago, blocked, copied, count, download, error, hidden_ai, length, not_checked, reason,
    repo_error, setting_error, site_break, split, time,
};
use curiosa_video::ErrorKind;

/// The time as sites give it.
pub fn now() -> Timestamp {
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed();
    now.map_or(0, |time| time.as_secs())
}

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
