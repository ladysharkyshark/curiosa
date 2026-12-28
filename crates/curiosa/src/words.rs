//! Words that only this app needs. The others are in the core.

use curiosa_core::types::{Timestamp, VideoItem};
use std::time::Duration;

pub use curiosa_core::words::{
    HIDDEN_AI_CREATOR, HIDDEN_AI_VIDEO, NO_RECOMMENDATIONS, ago, blocked, copied, count, error,
    hidden_ai, recommends_with_login, repo_error, setting_error, site_break, time,
};
use curiosa_video::ErrorKind;

/// The time as sites give it.
pub fn now() -> Timestamp {
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed();
    now.map_or(0, |time| time.as_secs())
}

/// `18 min` or `2 h 18 min`.
pub fn length(length: Duration) -> String {
    let minutes = length.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// What there is to say about a video, below its title.
pub fn about(site: &str, item: &VideoItem) -> String {
    let facts = [
        Some(format!("On {site}")),
        item.views.map(|views| format!("{} views", count(views))),
        item.rating.map(|rating| format!("liked by {rating}%")),
        item.uploaded.map(|uploaded| format!("uploaded {}", ago(uploaded, now()))),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The first sentence, which can be a heading, and the others.
pub fn split(words: &str) -> (&str, &str) {
    match words.find(". ").or_else(|| words.find(".\n")) {
        Some(end) => (&words[..=end], words[end + 1..].trim_start()),
        None => (words, ""),
    }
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
