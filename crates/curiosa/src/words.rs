//! Words that only this app needs. The others are in the core.

use curiosa_core::types::Timestamp;
use curiosa_core::words::{self, PlayProblem};

pub use curiosa_core::words::{
    HIDDEN_AI_CREATOR, HIDDEN_AI_VIDEO, NO_COMMENTS, NO_RECOMMENDATIONS, about, ago, blocked,
    comment, copied, count, day, download, error, feed_end, hidden_ai, length, missing,
    no_comments, not_checked, recommends_with_login, replies, repo_error, setting_error,
    site_break, split, time, watched,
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
        ErrorKind::NotFound | ErrorKind::Forbidden => words::playback(PlayProblem::Refused),
        ErrorKind::Read => words::playback(PlayProblem::Connection),
        ErrorKind::Unsupported => words::playback(PlayProblem::Unsupported),
        ErrorKind::Decode => words::playback(PlayProblem::Damaged),
        _ => words::playback(PlayProblem::Other),
    };
    format!("{what}\n({error})")
}
