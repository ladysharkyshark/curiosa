//! Tells sites what someone does here, if they turned that on for the site.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::types::Error;
use crate::{Answer, Core, LibraryError, SiteVideo, What};

/// Between two messages about a video that plays. The core gets the position more often.
const PAUSE: Duration = Duration::from_secs(15);

/// So that messages to the sites arrive in order.
#[derive(Default)]
pub(crate) struct Sends {
    last: Mutex<Option<Last>>,
    turn: tokio::sync::Mutex<()>,
}

/// The last message that was sent or waits for its turn.
struct Last {
    site: String,
    video: String,
    number: u64,
    at: Instant,
}

impl Sends {
    /// The number of a new message, or `None` if it isn't time for one yet.
    fn next(&self, site: &str, video: &str, stopped: bool) -> Option<u64> {
        let mut last = self.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = last.as_ref().filter(|last| last.site == site && last.video == video);
        if same.is_some_and(|last| !stopped && last.at.elapsed() < PAUSE) {
            return None;
        }
        let number = last.as_ref().map_or(0, |last| last.number + 1);
        *last = Some(Last { site: site.into(), video: video.into(), number, at: Instant::now() });
        Some(number)
    }

    /// Whether there is a newer message about the same video, so that this one says nothing new.
    fn is_old(&self, site: &str, video: &str, number: u64) -> bool {
        let last = self.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let same = last.as_ref().filter(|last| last.site == site && last.video == video);
        same.is_some_and(|last| last.number != number)
    }
}

impl Core {
    /// Remembers in the library where a video is, and tells the site if someone wants that. Call it
    /// every few seconds, and with `stopped` when the video pauses, ends or closes.
    ///
    /// Returns whether it counts as watched, see [`Library::watched_to`](crate::Library::watched_to).
    pub fn watched_to(
        &self,
        site: &str,
        video: &str,
        position: Duration,
        length: Option<Duration>,
        stopped: bool,
    ) -> Result<bool, LibraryError> {
        let watched = self.library().watched_to(site, video, position, length);
        if !self.library().settings().history_paused && self.sends_watched(site) {
            self.report(site, video, (position, length), stopped);
        }
        watched
    }

    /// Remembers in the library that someone watched a short to the end, and tells the site if someone
    /// wants that.
    pub(crate) fn watched_short(
        &self,
        video: &SiteVideo,
        length: Option<Duration>,
    ) -> Result<(), LibraryError> {
        let result = self.library().watched_short(video, length);
        if !self.library().settings().history_paused && self.sends_watched(&video.site) {
            let end = length.unwrap_or_default();
            self.report(&video.site, &video.item.id, (end, length), true);
        }
        result
    }

    fn report(
        &self,
        site: &str,
        video: &str,
        (position, length): (Duration, Option<Duration>),
        stopped: bool,
    ) {
        // There is none any more while the app closes.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let Some(number) = self.0.sends.next(site, video, stopped) else { return };
        let seconds = |time: Duration| u32::try_from(time.as_secs()).unwrap_or(u32::MAX);
        let (position, length) = (seconds(position), length.map(seconds));
        let (core, site, video) = (self.clone(), site.to_owned(), video.to_owned());
        runtime.spawn(async move {
            let _turn = core.0.sends.turn.lock().await;
            // They can have turned it off or logged out while this was waiting.
            if core.0.sends.is_old(&site, &video, number) || !core.sends_watched(&site) {
                return;
            }
            let answer = core.ask(&site, |site| async move {
                site.report_watched(video, position, length).await
            });
            // The next one can work, and the video goes on.
            if let Err(error) = answer.await {
                log::info!("{site}: could not send what was watched: {error}");
            }
        });
    }

    /// Adds a video to someone's favourites on the site, or removes it. Fails if they didn't
    /// [turn that on](Self::sends_favourites).
    pub fn set_favourite(&self, site: &str, video: &str, favourite: bool) -> Answer<'static, ()> {
        if !self.sends_favourites(site) {
            return Box::pin(async { Err(Error::Unsupported.into()) });
        }
        let video = video.to_owned();
        let answer = self
            .call_logged_in(site, |site| async move { site.set_favourite(video, favourite).await });
        let core = self.clone();
        Box::pin(async move {
            answer.await?;
            // The list has changed.
            core.ask_again(&What::Favourites);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_not_too_often_but_always_the_end() {
        let sends = Sends::default();
        assert_eq!(sends.next("a", "1", false), Some(0));
        assert_eq!(sends.next("a", "1", false), None);
        assert_eq!(sends.next("a", "1", true), Some(1));
        assert!(sends.is_old("a", "1", 0) && !sends.is_old("a", "1", 1));
        assert_eq!(sends.next("a", "2", false), Some(2));
        // The end of the video before still has to arrive.
        assert!(!sends.is_old("a", "1", 1));
    }
}
