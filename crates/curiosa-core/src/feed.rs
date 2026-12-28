use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use crate::types::{CreatorItem, HomeSection, VideoPage};
use crate::{CallError, Library, Search, Share, SiteVideo};

/// How many pages of a site in a row may have nothing to show. Without a limit, it could go on
/// forever.
const EMPTY_PAGES: u32 = 5;

/// How many more rows a list gets at least from the pages that it loads, if they have enough videos.
const ROWS: f64 = 24.0;

/// For sites that don't say how many videos they have.
const USUAL_SIZE: u64 = 1_000_000;

/// What a [`Feed`] shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A list for someone who isn't looking for anything yet, of the sites that have it.
    Home(HomeSection),
    /// What the sites find.
    Search(Search),
    /// What someone saved on the sites that they are logged in to.
    Favourites,
    /// Short videos. [`Shorts`](crate::Shorts) shows one after the other.
    Shorts,
    /// The videos of a creator, who is on one site.
    Creator {
        /// The site's ID.
        site: String,
        /// The creator's ID.
        id: String,
        /// The creator's name, only to show it.
        name: String,
    },
    /// The videos of a niche, which is on one site.
    Niche {
        /// The site's ID.
        site: String,
        /// The niche's ID.
        id: String,
        /// The niche's name, only to show it.
        name: String,
    },
}

/// Pages of all sites, mixed into one list that goes on as someone scrolls.
///
/// Larger sites get more places, see [`Share`]. A site whose page has more videos than it gets places for
/// keeps the others for later, and isn't asked for its next page before they run out.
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
    /// All that are in the list, also the hidden ones.
    all: Vec<Arc<SiteVideo>>,
    visible: Vec<Arc<SiteVideo>>,
    /// Whether the creator is hidden, on their own page.
    hides_creator: bool,
    /// Whether someone wants to see the hidden ones in this list.
    shows_ai: bool,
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
    /// Whether it ended because there were only hidden videos for some pages.
    gave_up: bool,
    state: FeedState,
    /// Videos that have no place in the list yet.
    waiting: Vec<Arc<SiteVideo>>,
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
            What::Creator { site, .. } | What::Niche { site, .. } => id == site,
            _ => true,
        };
        let site = |id| FeedSite {
            id,
            cursor: None,
            empty_pages: 0,
            gave_up: false,
            state: FeedState::More,
            waiting: vec![],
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

    /// Whether it doesn't load anything, but could load [`more`](Self::more).
    pub fn waits(&self) -> bool {
        let any = |test: fn(&FeedState) -> bool| self.sites.iter().any(|site| test(&site.state));
        !self.hides_creator
            && !any(|state| matches!(state, FeedState::Loading))
            && any(|state| matches!(state, FeedState::More))
    }

    /// Whether a site failed with its first page, so that nothing of it is in the list.
    pub fn failed_first(&self, site: &str) -> bool {
        self.sites.iter().any(|other| {
            other.id == site
                && other.cursor.is_none()
                && matches!(other.state, FeedState::Failed(_))
        })
    }

    /// The next page of every site that has one and soon needs it. Call it at the start, and when someone
    /// gets close to the end.
    pub fn more(&mut self) -> Vec<PageRequest> {
        if self.hides_creator {
            return vec![];
        }
        self.round = self.all.len();
        let (library, shows_ai) = (&self.library, self.shows_ai);
        let distances = self.distances();
        let runs_out = |site: &FeedSite, distance: f64| {
            let left = site.waiting.iter().filter(|video| shows_ai || !library.hides(video));
            matches!(site.state, FeedState::More) && (left.count() as f64) * distance < ROWS
        };
        let sites = self.sites.iter_mut().zip(distances);
        let ready = sites.filter(|(site, distance)| runs_out(site, *distance));
        ready.map(|(site, _)| site.load()).collect()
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
                // The others don't wait for it.
                return self.mix(at_top);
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

        site.waiting.extend(new);
        self.mix(at_top);
    }

    /// Gives the videos that may still move their places, and those that wait.
    ///
    /// Every site gets a place in regular distances. The list ends where the next video of a site is
    /// missing that has another page. It doesn't wait for sites that are still loading.
    fn mix(&mut self, at_top: bool) {
        let start = if at_top { self.round } else { self.round.max(self.seen) };
        let moving = self.all.split_off(start.min(self.all.len()));
        for site in &mut self.sites {
            let own = moving.iter().filter(|video| video.site == site.id).cloned();
            site.waiting = own.chain(site.waiting.drain(..)).collect();
        }
        let distances = self.distances();
        let hides = |video: &SiteVideo| !self.shows_ai && self.library.hides(video);
        let mut end: Option<(f64, usize)> = None;
        let mut places = Vec::new();
        for (index, (site, distance)) in self.sites.iter_mut().zip(distances).enumerate() {
            // What someone has seen counts, so that no site starts again with each page.
            let before = self.all.iter().rev().filter(|video| !hides(video));
            let since = before.take(distance.ceil() as usize).position(|v| v.site == site.id);
            let mut place = since.map_or(0.0, |since| (distance - (since + 1) as f64).max(0.0));
            for video in site.waiting.drain(..) {
                let hidden = hides(&video);
                places.push(((place, index), video));
                // A hidden one takes no place from the others.
                place += if hidden { 0.0 } else { distance };
            }
            // A site that had nothing to show doesn't stop the others.
            let missing = matches!(site.state, FeedState::More) && site.empty_pages == 0;
            if missing && end.is_none_or(|end| order((place, index), end).is_lt()) {
                end = Some((place, index));
            }
        }
        // This keeps the order of each site.
        places.sort_by(|(a, _), (b, _)| order(*a, *b));
        for (place, video) in places {
            if end.is_none_or(|end| order(place, end).is_le()) {
                self.all.push(video);
            } else {
                self.sites[place.1].waiting.push(video);
            }
        }
        self.refresh();
    }

    /// How many places are from one video of each site to its next one.
    fn distances(&self) -> Vec<f64> {
        let settings = self.library.settings();
        let share = |site: &FeedSite| {
            // Nobody saves more only because there is more.
            let size = match self.what {
                What::Favourites => USUAL_SIZE,
                _ => self.library.size(&site.id).unwrap_or(USUAL_SIZE),
            };
            weight(size, settings.shares.get(&site.id).copied().unwrap_or_default())
        };
        let shares: Vec<_> = self.sites.iter().map(share).collect();
        let takes_part = |site: &FeedSite| {
            !site.waiting.is_empty() || matches!(site.state, FeedState::More | FeedState::Loading)
        };
        let sites = self.sites.iter().zip(&shares).filter(|(site, _)| takes_part(site));
        let all: f64 = sites.map(|(_, share)| share).sum();
        // One that takes no part has nothing to place.
        shares.iter().map(|share| (all / share).max(1.0)).collect()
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

/// Which place comes first. Two sites can have the same, and then their order decides.
fn order(a: (f64, usize), b: (f64, usize)) -> Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
}

/// How many places a site gets, compared with others. It grows with the number of digits of the size, so
/// that small sites don't disappear.
fn weight(size: u64, share: Share) -> f64 {
    let size = (size.max(10) as f64).log10();
    match share {
        Share::Less => size / 2.0,
        Share::Normal => size,
        Share::More => size * 2.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::item;

    fn order(feed: &Feed) -> String {
        feed.videos().iter().map(|video| video.site.as_str()).collect()
    }

    fn page(ids: std::ops::Range<u32>, next: Option<&str>) -> Result<VideoPage, Arc<CallError>> {
        let items = ids.map(|id| item(&id.to_string())).collect();
        Ok(VideoPage { items, next: next.map(Into::into) })
    }

    fn feed(what: What) -> Feed {
        Feed::new(what, ["a".to_owned(), "b".to_owned()], Library::in_memory().unwrap())
    }

    /// Sites with these sizes, that all have loaded a page with so many videos.
    fn sites(sizes: &[(&str, u64)], videos: u32) -> Feed {
        let library = Library::in_memory().unwrap();
        sizes.iter().for_each(|(site, size)| library.set_size(site, 1, Some(*size)));
        let names = sizes.iter().map(|(site, _)| (*site).to_owned());
        let mut feed = Feed::new(What::Home(HomeSection::Popular), names, library);
        assert_eq!(feed.more().len(), sizes.len());
        for (site, _) in sizes {
            feed.loaded(site, page(0..videos, Some("2")), true);
        }
        feed
    }

    fn count(feed: &Feed, site: &str) -> usize {
        feed.videos().iter().filter(|video| video.site == site).count()
    }

    #[test]
    fn sites_of_the_same_size_take_turns() {
        let feed = sites(&[("a", 5000), ("b", 5000), ("c", 5000)], 3);
        assert_eq!(order(&feed), "abcabcabc");
    }

    #[test]
    fn larger_sites_get_more_places_but_small_ones_do_not_disappear() {
        let feed = sites(&[("a", 1_000), ("b", 1_000_000), ("c", 1_000_000)], 40);
        assert!(order(&feed).starts_with("abcbcabcbc"), "{}", order(&feed));
        assert_eq!([count(&feed, "a"), count(&feed, "b"), count(&feed, "c")], [21, 40, 40]);
        for (small, large) in [(0, 1), (1, 10), (5_000, 10_000_000)] {
            let (small, large) = (weight(small, Share::Normal), weight(large, Share::Normal));
            assert!((0.5..=1.0).contains(&(small / large)), "{small} {large}");
        }
    }

    #[test]
    fn someone_can_change_the_share_of_a_site() {
        let mut feed = sites(&[("a", 5000), ("b", 5000)], 8);
        feed.library
            .change_settings(|settings| {
                settings.shares.insert("a".into(), Share::Less);
            })
            .unwrap();
        feed.mix(true);
        assert_eq!([count(&feed, "a"), count(&feed, "b")], [5, 8]);
        feed.library
            .change_settings(|settings| {
                settings.shares.insert("a".into(), Share::More);
            })
            .unwrap();
        feed.mix(true);
        assert_eq!([count(&feed, "a"), count(&feed, "b")], [8, 4]);
    }

    #[test]
    fn favourites_do_not_depend_on_the_size() {
        let mut feed = sites(&[("a", 1_000), ("b", 1_000_000)], 6);
        assert_ne!(count(&feed, "a"), count(&feed, "b"));
        feed.what = What::Favourites;
        feed.mix(true);
        assert_eq!(order(&feed), "abababababab");
    }

    #[test]
    fn a_page_is_only_loaded_when_the_videos_run_out() {
        let mut feed = sites(&[("a", 1_000), ("b", 1_000_000)], 40);
        let (mut asked, mut next) = (vec![], 40);
        for _ in 0..8 {
            let before: Vec<_> = feed.videos().to_vec();
            let requests = feed.more();
            assert!(!requests.is_empty(), "it would be stuck");
            for request in requests {
                asked.push(request.site.clone());
                feed.loaded(&request.site, page(next..next + 40, Some(&next.to_string())), false);
                next += 40;
            }
            assert!(feed.videos().len() >= before.len() + ROWS as usize);
            assert!(feed.videos().iter().zip(&before).all(|(now, then)| Arc::ptr_eq(now, then)));
        }
        let asks = |site| asked.iter().filter(|other| *other == site).count();
        assert_eq!([asks("a"), asks("b")], [4, 8]);
        // The mix is the same everywhere, also where one page ends.
        for part in order(&feed).as_bytes().as_chunks::<9>().0 {
            assert_eq!(part.iter().filter(|site| **site == b'a').count(), 3);
        }
    }

    #[test]
    fn all_videos_appear_when_the_others_end_or_fail() {
        let mut feed = sites(&[("a", 1_000), ("b", 1_000_000)], 40);
        assert_eq!(count(&feed, "a"), 21);
        assert_eq!(feed.more().len(), 1);
        feed.loaded("b", Err(Arc::new(CallError::TimedOut)), false);
        assert_eq!(count(&feed, "a"), 40);
        // It can still go on.
        feed.retry("b").unwrap();
        feed.loaded("b", page(40..60, None), false);
        assert_eq!([count(&feed, "a"), count(&feed, "b")], [40, 60]);
    }

    #[test]
    fn a_site_with_nothing_to_show_does_not_stop_the_others() {
        let mut feed = feed(What::Home(HomeSection::Popular));
        feed.more();
        feed.loaded("a", page(0..0, Some("2")), true);
        feed.loaded("b", page(0..4, Some("2")), true);
        assert_eq!(order(&feed), "bbbb");
        assert_eq!(feed.more().len(), 2);
    }

    #[test]
    fn hidden_videos_take_no_places() {
        let mut feed = feed(What::Home(HomeSection::Popular));
        feed.more();
        let mut items: Vec<_> = (0..6).map(|id| item(&id.to_string())).collect();
        items[..3].iter_mut().for_each(|item| item.ai = true);
        feed.loaded("a", Ok(VideoPage { items, next: None }), true);
        feed.loaded("b", page(0..3, None), true);
        assert_eq!((order(&feed), feed.hidden()), ("ababab".into(), 3));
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
        assert_eq!(order(&feed), "aababa");

        // Only one of them goes on, with a video that it had before.
        let request = PageRequest { site: "a".into(), cursor: Some("2".into()) };
        assert_eq!(feed.more(), [request]);
        feed.loaded("a", page(3..6, None), false);
        assert_eq!(order(&feed), "aababaaa");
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
    fn ai_videos_are_hidden_and_counted() {
        let mut feed = feed(What::Home(HomeSection::Recommended));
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
