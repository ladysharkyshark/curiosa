//! Tells sites what someone does here, if they turned that on for the site.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::types::{Error, Features, FollowTarget, Video};
use crate::{Answer, Core, LibraryError, SiteCreator, SiteNiche, SiteVideo};

/// Between two messages about a video that plays. The core gets the position more often.
const PAUSE: Duration = Duration::from_secs(15);
/// How many tickets are kept, see [`Video::view_ticket`].
const MAX_TICKETS: usize = 50;

/// So that messages to the sites arrive in order.
#[derive(Default)]
pub(crate) struct Sends {
    last: Mutex<Option<Last>>,
    /// The site, the video, and its ticket.
    tickets: Mutex<VecDeque<(String, String, String)>>,
    /// What was liked since the site last said whether it is, by site and video.
    likes: Mutex<HashMap<(String, String), bool>>,
    turn: tokio::sync::Mutex<()>,
}

/// The last message that was sent or waits for its turn.
struct Last {
    site: String,
    video: String,
    number: u64,
    at: Instant,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sends {
    /// Keeps what is needed to report a view of this video. The apps don't see it.
    pub(crate) fn opened(&self, site: &str, video: &mut Video) {
        let Some(ticket) = video.view_ticket.take() else { return };
        let mut tickets = lock(&self.tickets);
        tickets.retain(|(of, id, _)| of != site || *id != video.item.id);
        tickets.push_back((site.into(), video.item.id.clone(), ticket));
        if tickets.len() > MAX_TICKETS {
            tickets.pop_front();
        }
    }

    /// Each is only used once.
    fn ticket(&self, site: &str, video: &str) -> Option<String> {
        let mut tickets = lock(&self.tickets);
        let index = tickets.iter().position(|(of, id, _)| of == site && id == video)?;
        tickets.remove(index).map(|(_, _, ticket)| ticket)
    }

    /// Call it when the site says again whether someone likes the video.
    pub(crate) fn forget_like(&self, site: &str, video: &str) {
        lock(&self.likes).remove(&(site.into(), video.into()));
    }

    /// The number of a new message, or `None` if it isn't time for one yet.
    fn next(&self, site: &str, video: &str, stopped: bool) -> Option<u64> {
        let mut last = lock(&self.last);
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
        let last = lock(&self.last);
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
        if !self.has(site, Features::REPORT_WATCHED) {
            return;
        }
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

    fn has(&self, site: &str, feature: Features) -> bool {
        self.site(site).is_some_and(|site| site.info().features.contains(feature))
    }

    /// Tells the site that someone watches a video, if they want that and the site counts views. Call it
    /// once, after a video has played for [`VIEW`](crate::playback::VIEW).
    pub(crate) fn viewed(&self, site: &str, video: &str) {
        let wanted =
            |core: &Self| core.sends_watched(site) && core.has(site, Features::REPORT_VIEW);
        if self.library().settings().history_paused || !wanted(self) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let (core, site, video) = (self.clone(), site.to_owned(), video.to_owned());
        runtime.spawn(async move {
            let _turn = core.0.sends.turn.lock().await;
            if !core.sends_watched(&site) {
                return;
            }
            let ticket = core.0.sends.ticket(&site, &video);
            let answer =
                core.ask(&site, |site| async move { site.report_view(video, ticket).await });
            match answer.await {
                Ok(()) => log::info!("{site}: told the site about a view"),
                Err(error) => log::info!("{site}: could not tell the site about a view: {error}"),
            }
        });
    }

    /// Likes a video on the site, or takes that back. Fails if someone didn't
    /// [turn that on](Self::sends_likes).
    pub fn set_liked(&self, site: &str, video: &str, liked: bool) -> Answer<'static, ()> {
        if !self.sends_likes(site) {
            return Box::pin(async { Err(Error::Unsupported.into()) });
        }
        let id = video.to_owned();
        let answer =
            self.call_logged_in(site, |site| async move { site.set_liked(id, liked).await });
        let (core, key) = (self.clone(), (site.to_owned(), video.to_owned()));
        Box::pin(async move {
            answer.await?;
            // Some sites have a list of favourites that this changes.
            core.ask_again(&crate::What::Favourites);
            lock(&core.0.sends.likes).insert(key, liked);
            Ok(())
        })
    }

    /// Whether someone likes a video on the site, if the site said so. Newer than what the video itself
    /// says, which can be from a list that was loaded before.
    pub fn is_liked(&self, site: &str, video: &Video) -> Option<bool> {
        let key = (site.to_owned(), video.item.id.clone());
        let now = lock(&self.0.sends.likes).get(&key).copied();
        video.liked.map(|before| now.unwrap_or(before))
    }

    /// Follows a creator in the library, or stops that. The answer is for telling the site, if someone
    /// [wants that](Self::sends_subscriptions), and does nothing otherwise. If the site can't be told,
    /// the library keeps the change.
    pub fn subscribe(
        &self,
        creator: &SiteCreator,
        subscribed: bool,
    ) -> Result<Answer<'static, ()>, LibraryError> {
        let (site, id) = (creator.site.clone(), creator.item.id.clone());
        if subscribed {
            self.library().subscribe(creator)?;
        } else {
            self.library().unsubscribe(&site, &id)?;
        }
        Ok(self.tell(site, FollowTarget::Creator(id), subscribed))
    }

    /// The same for a niche. Fails while incognito if it isn't followed yet.
    pub fn follow_niche(
        &self,
        niche: &SiteNiche,
        followed: bool,
    ) -> Result<Answer<'static, ()>, LibraryError> {
        let (site, id) = (niche.site.clone(), niche.item.id.clone());
        if followed {
            self.library().follow_niche(niche)?;
        } else {
            self.library().unfollow_niche(&site, &id)?;
        }
        Ok(self.tell(site, FollowTarget::Niche(id), followed))
    }

    /// Tells the site whom or what someone follows, if they want that.
    fn tell(&self, site: String, target: FollowTarget, follows: bool) -> Answer<'static, ()> {
        if !self.sends_subscriptions(&site) {
            return Box::pin(async { Ok(()) });
        }
        let core = self.clone();
        Box::pin(async move {
            let _turn = core.0.sends.turn.lock().await;
            let now = match &target {
                FollowTarget::Creator(id) => core.library().is_subscribed(&site, id),
                FollowTarget::Niche(id) => core.library().follows_niche(&site, id),
            };
            // They changed their mind while this was waiting, and that has a message of its own.
            if now.is_ok_and(|now| now != follows) {
                return Ok(());
            }
            let answer = core.call_logged_in(&site, |site| async move {
                site.set_subscribed(target, follows).await
            });
            answer.await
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
