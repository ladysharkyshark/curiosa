use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::types::{CreatorItem, HomeSection, VideoPage};
use crate::{CallError, Library, Reason, Recommendations, Search, SiteVideo};

/// How many pages of a site in a row may have nothing to show. Without a limit, it could go on
/// forever.
const EMPTY_PAGES: u32 = 5;

/// What a [`Feed`] shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// What Curiosa recommends. No site is asked for it: give what
    /// [`Core::recommend`](crate::Core::recommend) returns to [`Feed::recommend`].
    Recommended,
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
/// It leaves out videos that were made with AI, see [`Library::hides`], and counts them.
///
/// [`Core::page`]: crate::Core::page
pub struct Feed {
    what: What,
    library: Library,
    sites: Vec<FeedSite>,
    /// All of them, also the hidden ones.
    all: Vec<Arc<SiteVideo>>,
    visible: Vec<Arc<SiteVideo>>,
    /// Whether the creator is hidden, on their own page.
    hides_creator: bool,
    /// Whether someone wants to see the hidden ones in this list.
    shows_ai: bool,
    /// Sites repeat videos when new ones push them to the next page.
    known: HashSet<(String, String)>,
    /// Why the videos are recommended, if they are, by site and ID.
    reasons: HashMap<(String, String), Reason>,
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
    /// Whether it ended because there were only hidden videos for some pages.
    gave_up: bool,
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
    pub fn new(what: What, sites: impl IntoIterator<Item = String>, library: Library) -> Self {
        let wanted = |id: &String| match &what {
            What::Creator { site, .. } => id == site,
            _ => true,
        };
        let site = |id| FeedSite {
            id,
            cursor: None,
            empty_pages: 0,
            gave_up: false,
            state: FeedState::More,
        };
        let sites = sites.into_iter().filter(wanted).map(site).collect();
        let mut feed = Self {
            what,
            library,
            sites,
            all: vec![],
            visible: vec![],
            hides_creator: false,
            shows_ai: false,
            known: HashSet::new(),
            reasons: HashMap::new(),
            round: 0,
            seen: 0,
        };
        feed.refresh();
        feed
    }

    /// What it shows.
    pub fn what(&self) -> &What {
        &self.what
    }

    /// The videos so far, without the hidden ones.
    pub fn videos(&self) -> &[Arc<SiteVideo>] {
        &self.visible
    }

    /// How many videos so far are hidden, because they were made with AI.
    pub fn hidden(&self) -> usize {
        self.all.len() - self.visible.len()
    }

    /// Whether this is the page of a creator who is hidden. Then it asks the site for nothing.
    pub fn hides_creator(&self) -> bool {
        self.hides_creator
    }

    /// Shows the hidden videos too, only in this list. Then there can be [`more`](Self::more).
    pub fn show_ai(&mut self) {
        self.shows_ai = true;
        self.refresh();
    }

    /// Hides and shows videos again. Call it when the settings or marks of the library changed.
    pub fn refresh(&mut self) {
        let library = &self.library;
        let hides = !self.shows_ai && library.settings().hide_ai;
        self.hides_creator = hides
            && matches!(&self.what, What::Creator { site, id, name } if {
                let (id, name) = (id.clone(), name.clone());
                library.is_ai_creator(site, &CreatorItem { id, name, avatar: None, ai: false })
            });
        let shown = |video: &&Arc<SiteVideo>| !hides || !library.is_ai(video);
        self.visible = if self.hides_creator {
            vec![]
        } else {
            self.all.iter().filter(shown).cloned().collect()
        };
        if !hides {
            for site in self.sites.iter_mut().filter(|site| site.gave_up) {
                (site.gave_up, site.empty_pages, site.state) = (false, 0, FeedState::More);
            }
        }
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
        if self.hides_creator {
            return vec![];
        }
        self.round = self.all.len();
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
        let hides = |video: &Arc<SiteVideo>| !self.shows_ai && self.library.hides(video);
        site.empty_pages = if new.iter().all(hides) { site.empty_pages + 1 } else { 0 };
        // The same page forever would be a bug of the plugin.
        let has_next = page.next.is_some() && page.next != site.cursor;
        let more = has_next && site.empty_pages < EMPTY_PAGES;
        site.state = if more { FeedState::More } else { FeedState::End };
        site.gave_up = has_next && !more && !new.is_empty();
        site.cursor = page.next;

        let start = if at_top { self.round } else { self.round.max(self.seen) };
        let others = self.all.split_off(start.min(self.all.len()));
        self.all.extend(mix(others, new));
        self.refresh();
    }

    /// Shows these videos, for [`What::Recommended`].
    pub fn recommend(&mut self, list: &Recommendations) {
        self.all = list.videos.iter().map(|entry| entry.video.clone()).collect();
        let reasons = list.videos.iter().map(|entry| {
            let SiteVideo { site, item } = &*entry.video;
            ((site.clone(), item.id.clone()), entry.reason.clone())
        });
        self.reasons = reasons.collect();
        self.refresh();
    }

    /// Why a video is recommended, if it is.
    pub fn reason(&self, video: &SiteVideo) -> Option<&Reason> {
        self.reasons.get(&(video.site.clone(), video.item.id.clone()))
    }

    /// Remembers that a video was visible.
    pub fn shown(&mut self, video: &Arc<SiteVideo>) {
        if let Some(index) = self.all.iter().position(|other| Arc::ptr_eq(other, video)) {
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
        Feed::new(what, ["a".to_owned(), "b".to_owned()], Library::in_memory().unwrap())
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
        let mut feed = feed(What::Home(HomeSection::Popular));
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
        let mut feed = feed(What::Home(HomeSection::Popular));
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
    fn ai_videos_are_hidden_and_counted() {
        let mut feed = feed(What::Home(HomeSection::Popular));
        let library = feed.library.clone();
        feed.more();
        let mut items: Vec<_> = (0..4).map(|id| item(&id.to_string())).collect();
        items[1].ai = true;
        feed.loaded("a", Ok(VideoPage { items, next: Some("2".into()) }), true);
        let ids = |feed: &Feed| {
            feed.videos().iter().map(|video| video.item.id.as_str()).collect::<String>()
        };
        assert_eq!((ids(&feed), feed.hidden()), ("023".into(), 1));

        // Someone's own marks work at once, and count more than the site.
        let mark = |id: &str, ai| {
            library.mark_ai(&SiteVideo { site: "a".into(), item: item(id) }, ai).unwrap();
        };
        mark("2", true);
        mark("1", false);
        feed.refresh();
        assert_eq!((ids(&feed), feed.hidden()), ("013".into(), 1));
        library.change_settings(|settings| settings.hide_ai = false).unwrap();
        feed.refresh();
        assert_eq!((ids(&feed), feed.hidden()), ("0123".into(), 0));
        library.change_settings(|settings| settings.hide_ai = true).unwrap();
        feed.show_ai();
        assert_eq!((ids(&feed), feed.hidden()), ("0123".into(), 0));
    }

    #[test]
    fn a_list_that_only_had_ai_videos_goes_on_if_they_are_shown() {
        let what = What::Creator { site: "a".into(), id: "1".into(), name: "A".into() };
        let mut feed = feed(what);
        let mut asked = 0;
        while let [_] = feed.more()[..] {
            asked += 1;
            let mut ai = item(&asked.to_string());
            ai.ai = true;
            let next = Some((asked + 1).to_string());
            feed.loaded("a", Ok(VideoPage { items: vec![ai], next }), true);
        }
        assert_eq!((asked, feed.hidden()), (EMPTY_PAGES, 5));
        feed.refresh();
        assert!(feed.more().is_empty());
        feed.show_ai();
        assert_eq!((feed.more().len(), feed.videos().len()), (1, 5));
    }

    #[test]
    fn asks_for_no_videos_of_a_hidden_creator() {
        let what = What::Creator { site: "b".into(), id: "1".into(), name: "B".into() };
        let mut feed = feed(what);
        let item = CreatorItem { id: "1".into(), name: "B".into(), avatar: None, ai: false };
        let creator = crate::SiteCreator { site: "b".into(), item };
        feed.library.mark_ai_creator(&creator, true).unwrap();
        feed.refresh();
        assert!(feed.hides_creator() && feed.more().is_empty());
        feed.show_ai();
        assert_eq!(feed.more().len(), 1);
    }

    #[test]
    fn a_creator_is_on_one_site() {
        let what = What::Creator { site: "b".into(), id: "1".into(), name: "B".into() };
        let sites: Vec<_> = feed(what).more().into_iter().map(|request| request.site).collect();
        assert_eq!(sites, ["b"]);
    }
}
