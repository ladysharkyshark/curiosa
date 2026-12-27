use std::collections::HashSet;
use std::sync::Arc;

use crate::types::{HomeSection, VideoPage};
use crate::{CallError, Search, SiteVideo};

/// How many pages of a site in a row may have nothing to show. Without a limit, it could go on
/// forever.
const EMPTY_PAGES: u32 = 5;

/// What a [`Feed`] shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A list for someone who isn't looking for anything yet, of the sites that have it.
    Home(HomeSection),
    /// What the sites find.
    Search(Search),
    /// What someone saved on the sites that they are logged in to.
    Favourites,
    /// The videos of a creator, who is on one site.
    Creator {
        /// The site's ID.
        site: String,
        /// The creator's ID.
        id: String,
        /// The creator's name, only to show it.
        name: String,
    },
}

/// Pages of all sites, mixed into one list that goes on as someone scrolls.
///
/// It does no work by itself. Send what [`more`](Self::more) returns to [`Core::page`], and give the
/// answers to [`loaded`](Self::loaded), in any order.
///
/// [`Core::page`]: crate::Core::page
#[derive(Debug)]
pub struct Feed {
    what: What,
    sites: Vec<FeedSite>,
    videos: Vec<Arc<SiteVideo>>,
    /// Sites repeat videos when new ones push them to the next page.
    known: HashSet<(String, String)>,
    /// Where the pages that were loaded last begin.
    round: usize,
    /// How many videos have been visible.
    seen: usize,
}

#[derive(Debug)]
struct FeedSite {
    id: String,
    /// Of the page that comes next, or that is loading or failed.
    cursor: Option<String>,
    empty_pages: u32,
    state: FeedState,
}

/// What a site does in a [`Feed`].
#[derive(Clone, Debug)]
pub enum FeedState {
    /// It has another page.
    More,
    /// We wait for an answer.
    Loading,
    /// That was everything.
    End,
    /// It can be [tried again](Feed::retry).
    Failed(Arc<CallError>),
}

/// A page to get for a [`Feed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    /// The site's ID.
    pub site: String,
    /// `None` for the first page.
    pub cursor: Option<String>,
}

impl Feed {
    /// An empty list with these sites, by ID.
    pub fn new(what: What, sites: impl IntoIterator<Item = String>) -> Self {
        let wanted = |id: &String| match &what {
            What::Creator { site, .. } => id == site,
            _ => true,
        };
        let site = |id| FeedSite { id, cursor: None, empty_pages: 0, state: FeedState::More };
        let sites = sites.into_iter().filter(wanted).map(site).collect();
        Self { what, sites, videos: vec![], known: HashSet::new(), round: 0, seen: 0 }
    }

    /// What it shows.
    pub fn what(&self) -> &What {
        &self.what
    }

    /// The videos so far.
    pub fn videos(&self) -> &[Arc<SiteVideo>] {
        &self.videos
    }

    /// The IDs of the sites, and what they do.
    pub fn sites(&self) -> impl Iterator<Item = (&str, &FeedState)> {
        self.sites.iter().map(|site| (site.id.as_str(), &site.state))
    }

    /// Whether a site failed with its first page, so that nothing of it is in the list.
    pub fn failed_first(&self, site: &str) -> bool {
        self.sites.iter().any(|other| {
            other.id == site
                && other.cursor.is_none()
                && matches!(other.state, FeedState::Failed(_))
        })
    }

    /// The next page of every site that has one. Call it at the start, and when someone gets close to
    /// the end.
    pub fn more(&mut self) -> Vec<PageRequest> {
        self.round = self.videos.len();
        let ready = self.sites.iter_mut().filter(|site| matches!(site.state, FeedState::More));
        ready.map(FeedSite::load).collect()
    }

    /// Tries a site again that failed.
    pub fn retry(&mut self, site: &str) -> Option<PageRequest> {
        let mut failed =
            self.sites.iter_mut().filter(|site| matches!(site.state, FeedState::Failed(_)));
        failed.find(|other| other.id == site).map(FeedSite::load)
    }

    /// Takes the answer to a [`PageRequest`].
    ///
    /// Videos that were [`shown`](Self::shown) stay where they are, except while someone is still at
    /// the top, because the fastest site would otherwise have it for itself.
    pub fn loaded(&mut self, site: &str, page: Result<VideoPage, Arc<CallError>>, at_top: bool) {
        let Some(site) = self.sites.iter_mut().find(|other| other.id == site) else { return };
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                site.state = FeedState::Failed(error);
                return;
            }
        };
        let fits = |item: &_| match &self.what {
            What::Search(search) => search.fits(item),
            _ => true,
        };
        let known = &mut self.known;
        let new: Vec<_> = page
            .items
            .into_iter()
            .filter(|item| fits(item) && known.insert((site.id.clone(), item.id.clone())))
            .map(|item| Arc::new(SiteVideo { site: site.id.clone(), item }))
            .collect();
        site.empty_pages = if new.is_empty() { site.empty_pages + 1 } else { 0 };
        // The same page forever would be a bug of the plugin.
        let more =
            page.next.is_some() && page.next != site.cursor && site.empty_pages < EMPTY_PAGES;
        site.state = if more { FeedState::More } else { FeedState::End };
        site.cursor = page.next;

        let start = if at_top { self.round } else { self.round.max(self.seen) };
        let others = self.videos.split_off(start.min(self.videos.len()));
        self.videos.extend(mix(others, new));
    }

    /// Remembers that a video was visible.
    pub fn shown(&mut self, video: &Arc<SiteVideo>) {
        if let Some(index) = self.videos.iter().position(|other| Arc::ptr_eq(other, video)) {
            self.seen = self.seen.max(index + 1);
        }
    }
}

impl FeedSite {
    fn load(&mut self) -> PageRequest {
        self.state = FeedState::Loading;
        PageRequest { site: self.id.clone(), cursor: self.cursor.clone() }
    }
}

/// Spreads the videos of another site evenly among the ones that are there.
fn mix(videos: Vec<Arc<SiteVideo>>, new: Vec<Arc<SiteVideo>>) -> Vec<Arc<SiteVideo>> {
    let sites = videos.iter().map(|video| &video.site).collect::<HashSet<_>>().len();
    let mut mixed = Vec::with_capacity(videos.len() + new.len());
    let (mut videos, mut new) = (videos.into_iter(), new.into_iter());
    loop {
        let before = mixed.len();
        mixed.extend(videos.by_ref().take(sites));
        mixed.extend(new.next());
        if mixed.len() == before {
            return mixed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::item;

    fn videos(site: &str, count: usize) -> Vec<Arc<SiteVideo>> {
        let video = |index: usize| SiteVideo { site: site.into(), item: item(&index.to_string()) };
        (0..count).map(video).map(Arc::new).collect()
    }

    fn order(videos: &[Arc<SiteVideo>]) -> String {
        videos.iter().map(|video| video.site.as_str()).collect()
    }

    fn page(ids: std::ops::Range<u32>, next: Option<&str>) -> Result<VideoPage, Arc<CallError>> {
        let items = ids.map(|id| item(&id.to_string())).collect();
        Ok(VideoPage { items, next: next.map(Into::into) })
    }

    fn feed(what: What) -> Feed {
        Feed::new(what, ["a".to_owned(), "b".to_owned()])
    }

    #[test]
    fn sites_take_turns() {
        assert_eq!(order(&mix(videos("a", 3), videos("b", 5))), "abababbb");
        let three = mix(mix(videos("a", 2), videos("b", 2)), videos("c", 2));
        assert_eq!(order(&three), "abcabc");
        assert_eq!(order(&mix(vec![], videos("a", 2))), "aa");
        assert_eq!(order(&mix(videos("a", 2), vec![])), "aa");
    }

    #[test]
    fn visible_videos_stay() {
        let mut feed = feed(What::Home(HomeSection::Recommended));
        let requests = feed.more();
        assert_eq!(requests.len(), 2);
        assert!(feed.more().is_empty(), "they are still loading");
        feed.loaded("a", page(0..4, Some("2")), true);
        feed.shown(&feed.videos()[1].clone());
        feed.loaded("b", page(0..2, None), false);
        assert_eq!(order(feed.videos()), "aaabab");

        // Only one of them goes on, with a video that it had before.
        let request = PageRequest { site: "a".into(), cursor: Some("2".into()) };
        assert_eq!(feed.more(), [request]);
        feed.loaded("a", page(3..6, None), false);
        assert_eq!(order(feed.videos()), "aaababaa");
        assert!(feed.more().is_empty());
    }

    #[test]
    fn a_site_can_be_tried_again() {
        let mut feed = feed(What::Home(HomeSection::Recommended));
        feed.more();
        feed.loaded("a", Err(Arc::new(CallError::TimedOut)), true);
        assert!(feed.failed_first("a") && !feed.failed_first("b"));
        assert_eq!(feed.retry("b"), None);
        assert_eq!(feed.retry("a"), Some(PageRequest { site: "a".into(), cursor: None }));
        assert!(!feed.failed_first("a"));
    }

    #[test]
    fn looks_further_if_nothing_fits_but_not_forever() {
        let search = Search { min_duration: Some(100), ..Search::new("a") };
        let mut feed = feed(What::Search(search));
        let mut asked = 0;
        loop {
            let requests = feed.more();
            if requests.is_empty() {
                break;
            }
            asked += requests.len();
            for request in requests {
                let next = Some((asked + 1).to_string());
                let mut short = item(&asked.to_string());
                short.duration = Some(99);
                feed.loaded(&request.site, Ok(VideoPage { items: vec![short], next }), true);
            }
        }
        assert_eq!(asked, 2 * EMPTY_PAGES as usize);
        assert!(feed.videos().is_empty());
    }

    #[test]
    fn a_creator_is_on_one_site() {
        let what = What::Creator { site: "b".into(), id: "1".into(), name: "B".into() };
        let sites: Vec<_> = feed(what).more().into_iter().map(|request| request.site).collect();
        assert_eq!(sites, ["b"]);
    }
}
