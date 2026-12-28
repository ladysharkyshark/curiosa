//! Words that only this app needs. The others are in the core.

use curiosa_core::l10n;
use curiosa_core::types::Timestamp;
use curiosa_core::words::{self, PlayProblem};

pub use curiosa_core::words::{
    about, about_creator, about_niche, about_offer, about_repo, about_site, bare, before_install,
    breaks, comment, copied, day, download, download_button, error, feed_end, hidden_ai, length,
    missing, niches_end, not_checked, not_told_subscription, plugin_connects, plugin_source,
    recommends_with_login, replies, repo_error, repo_name, setting_error, split, time,
    waiting_update, watched,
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
        ErrorKind::MissingPlugin => l10n().play_missing_plugin(),
        ErrorKind::NotWayland => l10n().play_not_wayland(),
        ErrorKind::Display => l10n().play_display(),
        ErrorKind::NotFound | ErrorKind::Forbidden => words::playback(PlayProblem::Refused),
        ErrorKind::Read => words::playback(PlayProblem::Connection),
        ErrorKind::Unsupported => words::playback(PlayProblem::Unsupported),
        ErrorKind::Decode => words::playback(PlayProblem::Damaged),
        _ => words::playback(PlayProblem::Other),
    };
    format!("{what}\n({error})")
}
