//! Short videos, one after the other.

mod mix;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::types::{Media, Niche, ShortPage, Video, VideoPage};
use crate::{Answer, CallError, Core, Feed, FeedState, PageRequest, SiteVideo, What, stream};

/// How long the streams that came with a list are used. Their addresses expire, and then the site is
/// asked for the video itself.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// How many of them are kept.
const MAX_KEPT: usize = 300;
/// Someone who only swipes past is gone before the site is asked.
const SETTLE: Duration = Duration::from_millis(250);
/// How many shorts there have to be behind the current one before the next pages load.
const AHEAD: usize = 6;

/// The streams that came with lists. Only in memory, because their addresses can contain the user's IP
/// address.
#[derive(Default)]
pub(crate) struct ShortStreams(Mutex<VecDeque<Kept>>);

struct Kept {
    site: String,
    id: String,
    url: String,
    media: Media,
    niches: Vec<Niche>,
    liked: Option<bool>,
    view_ticket: Option<String>,
    at: Instant,
}

impl ShortStreams {
    /// Keeps the streams, and returns the rest as a page like all others.
    fn take(&self, site: &str, page: ShortPage) -> VideoPage {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let items = page.items.into_iter().map(|short| {
            if let Some(media) = short.media {
                all.retain(|kept| kept.site != site || kept.id != short.item.id);
                let (site, id) = (site.to_owned(), short.item.id.clone());
                all.push_back(Kept {
                    site,
                    id,
                    url: short.url,
                    media,
                    niches: short.niches,
                    liked: short.liked,
                    view_ticket: short.view_ticket,
                    at: Instant::now(),
                });
            }
            short.item
        });
        let items = items.collect();
        let too_many = all.len().saturating_sub(MAX_KEPT);
        all.drain(..too_many);
        VideoPage { items, next: page.next }
    }

    /// Each can be used once. If someone needs it again, it can be because it didn't work.
    fn get(&self, video: &SiteVideo) -> Option<Video> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|kept| kept.at.elapsed() < FRESH);
        let same = |kept: &Kept| kept.site == video.site && kept.id == video.item.id;
        let index = all.iter().position(same)?;
        let Kept { url, media, niches, liked, view_ticket, .. } = all.remove(index)?;
        Some(Video {
            item: video.item.clone(),
            url,
            description: None,
            performers: vec![],
            tags: vec![],
            related: vec![],
            liked,
            view_ticket,
            niches,
            media: Ok(media),
        })
    }
}

impl Core {
    /// A page of shorts. The answer isn't kept, because these lists change each time.
    pub(crate) fn shorts_page(
        &self,
        site: &str,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        let core = self.clone();
        let page = self.call(site, |site| mix::page(core, site, cursor));
        self.take_shorts(site, page)
    }

    /// Keeps the streams of a page, and returns the rest.
    pub(crate) fn take_shorts(
        &self,
        site: &str,
        page: Answer<'static, ShortPage>,
    ) -> Answer<'static, VideoPage> {
        let (core, id) = (self.clone(), site.to_owned());
        Box::pin(async move {
            let page = core.0.short_streams.take(&id, page.await?);
            crate::core::log_problem(core.library().found_ai(&id, &page.items).map(drop));
            Ok(page)
        })
    }

    /// The streams of a short. Only asks the site if they didn't come with the list.
    ///
    /// Without a description and other videos, if they did. [`video`](Self::video) has all of it.
    pub fn short(&self, video: &SiteVideo) -> Answer<'static, Video> {
        let Some(mut found) = self.0.short_streams.get(video) else {
            let (core, video) = (self.clone(), video.clone());
            return Box::pin(async move {
                tokio::time::sleep(SETTLE).await;
                core.video(&video.site, video.item.id).await
            });
        };
        if let Ok(media) = &mut found.media {
            stream::avoid(&mut media.streams, &self.0.slow_codecs);
        }
        self.0.sends.opened(&video.site, &mut found);
        let (core, site) = (self.clone(), self.media_site(&video.site));
        Box::pin(async move {
            // Someone who only swipes past is gone before this needs the network.
            if let Ok(Media { intro: Some(_), .. }) = &found.media {
                tokio::time::sleep(SETTLE).await;
            }
            if let (Some(site), Ok(media)) = (site, &mut found.media) {
                core.check_intro(&*site, &found.item.id, media).await;
            }
            Ok(found)
        })
    }
}

/// The shorts of all sites, of which one is visible.
///
/// Like a [`Feed`], it does no work by itself. After every change, the app sends what
/// [`pages`](Self::pages) and [`wanted`](Self::wanted) return to the [`Core`], and gives the answers back.
pub struct Shorts {
    feed: Feed,
    /// Which one is visible, as an index into the list, and which one that was.
    index: usize,
    current: Option<Arc<SiteVideo>>,
    details: HashMap<(String, String), ShortDetails>,
    /// Sites where the last video could not be loaded. Nothing is loaded ahead there, because it could be
    /// that the site has had enough of us.
    failing: HashSet<String>,
}

/// What is known about a short besides its row in the list.
#[derive(Clone, Debug)]
pub enum ShortDetails {
    /// We wait for the site.
    Loading,
    /// It can be played, unless its `media` is an error.
    Ready(Arc<Video>),
    /// It can be [tried again](Shorts::retry).
    Failed(Arc<CallError>),
}

impl Shorts {
    /// Starts with nothing.
    pub fn new(core: &Core) -> Self {
        Self {
            feed: core.feed(What::Shorts),
            index: 0,
            current: None,
            details: HashMap::new(),
            failing: HashSet::new(),
        }
    }

    /// The list behind it, for what the sites do and how many videos are hidden.
    pub fn feed(&self) -> &Feed {
        &self.feed
    }

    /// The one that is visible, or nothing if none is loaded.
    pub fn current(&self) -> Option<&Arc<SiteVideo>> {
        self.current.as_ref()
    }

    /// The one before or after it.
    pub fn neighbor(&self, forward: bool) -> Option<&Arc<SiteVideo>> {
        self.feed.videos().get(self.index.checked_add_signed(if forward { 1 } else { -1 })?)
    }

    /// Where the visible one is in the list.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Goes to another one. Returns whether there is one.
    pub fn go_to(&mut self, index: usize) -> bool {
        let there = index < self.feed.videos().len() && index != self.index;
        if there {
            self.index = index;
            self.settle();
        }
        there
    }

    /// Goes to the next one, or the one before.
    pub fn go(&mut self, forward: bool) -> bool {
        let index = self.index.checked_add_signed(if forward { 1 } else { -1 });
        index.is_some_and(|index| self.go_to(index))
    }

    /// Whether the visible one is the last, and more are on their way.
    pub fn is_loading(&self) -> bool {
        self.neighbor(true).is_none()
            && self.feed.sites().any(|(_, state)| matches!(state, FeedState::Loading))
    }

    /// Pages to load now.
    pub fn pages(&mut self) -> Vec<PageRequest> {
        let left = self.feed.videos().len().saturating_sub(self.index);
        if left > AHEAD || !self.feed.waits() { vec![] } else { self.feed.more() }
    }

    /// Takes the answer to one of [`pages`](Self::pages).
    pub fn page_loaded(&mut self, site: &str, page: Result<VideoPage, Arc<CallError>>) {
        self.feed.loaded(site, page, false);
        self.settle();
    }

    /// Tries the list of a site again that failed.
    pub fn retry_page(&mut self, site: &str) -> Option<PageRequest> {
        self.feed.retry(site)
    }

    /// The next one to ask [`Core::short`] about: the visible one, and once that is there, the next.
    /// Never more than one at a time, because sites refuse someone who asks too fast.
    ///
    /// Drop the call if someone moves on to another one, and say so with
    /// [`canceled`](Self::canceled).
    pub fn wanted(&mut self) -> Option<Arc<SiteVideo>> {
        let current = self.current.clone()?;
        let wanted = match self.details(&current) {
            None => current,
            Some(ShortDetails::Loading) => return None,
            Some(ShortDetails::Ready(_) | ShortDetails::Failed(_)) => {
                let next = self.neighbor(true).cloned()?;
                if self.details(&next).is_some() || self.failing.contains(&next.site) {
                    return None;
                }
                next
            }
        };
        // What someone has seen is asked for again, because the addresses expire.
        let near = self.near();
        self.details.retain(|key, _| near.contains(key));
        self.details.insert(key(&wanted), ShortDetails::Loading);
        Some(wanted)
    }

    /// The app no longer waits for this one.
    pub fn canceled(&mut self, video: &SiteVideo) {
        if let Some(ShortDetails::Loading) = self.details(video) {
            self.details.remove(&key(video));
        }
    }

    /// Takes the answer to [`wanted`](Self::wanted).
    pub fn loaded(&mut self, video: &SiteVideo, result: Result<Arc<Video>, Arc<CallError>>) {
        // Someone went on, and nobody needs it any more.
        if !matches!(self.details(video), Some(ShortDetails::Loading)) {
            return;
        }
        let details = match result {
            Ok(video) => ShortDetails::Ready(video),
            Err(error) => ShortDetails::Failed(error),
        };
        if matches!(details, ShortDetails::Failed(_)) {
            self.failing.insert(video.site.clone());
        } else {
            self.failing.remove(&video.site);
        }
        self.details.insert(key(video), details);
        // It can be known now that it was made with AI.
        self.refresh();
    }

    /// What is known about one.
    pub fn details(&self, video: &SiteVideo) -> Option<&ShortDetails> {
        self.details.get(&key(video))
    }

    /// Asks for the visible one again, because it failed or its streams don't work any more.
    pub fn retry(&mut self) {
        if let Some(current) = &self.current {
            self.details.remove(&key(current));
        }
    }

    /// Hides and shows videos again. Call it when the settings or marks of the library changed.
    pub fn refresh(&mut self) {
        self.feed.refresh();
        let videos = self.feed.videos();
        let current = self.current.as_ref();
        let place =
            current.and_then(|current| videos.iter().position(|video| Arc::ptr_eq(video, current)));
        // If it is hidden now, the next one takes its place.
        self.index = place.unwrap_or(self.index.min(videos.len().saturating_sub(1)));
        self.settle();
    }

    /// What is visible and what comes next may not move any more.
    fn settle(&mut self) {
        self.current = self.feed.videos().get(self.index).cloned();
        for video in self.current.clone().into_iter().chain(self.neighbor(true).cloned()) {
            self.feed.shown(&video);
        }
    }

    fn near(&self) -> HashSet<(String, String)> {
        let near = [self.neighbor(false), self.current(), self.neighbor(true)];
        near.into_iter().flatten().map(|video| key(video)).collect()
    }
}

fn key(video: &SiteVideo) -> (String, String) {
    (video.site.clone(), video.item.id.clone())
}

#[cfg(test)]
mod tests;
