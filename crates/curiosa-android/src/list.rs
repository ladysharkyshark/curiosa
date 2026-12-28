//! A list of videos that goes on as someone scrolls: the start page, search results, or a creator.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use curiosa_core::types::{Creator, CreatorItem, Error, HomeSection, Niche};
use curiosa_core::{
    CallError, Feed, FeedState, Login, PageRequest, SettingValues, Share, SiteCreator, What, l10n,
    words,
};

use crate::core::{Core, Problem};
use crate::known::{Known, Person, Rows, VideoRow};
use crate::niches::{self, NicheRow, NicheRows};
use crate::run::{Listener, Stop, changed_rows, load, log_problem};
use crate::search::SearchFor;
use crate::subscriptions::is_followed;

/// What a list shows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ListKind {
    /// What each site suggests to this visitor.
    Recommended,
    /// What many people watch.
    Popular,
    /// The newest videos.
    Newest,
    /// What someone likes on the sites where they are logged in.
    Favorites,
    /// What the sites find.
    Search {
        /// Words and filters.
        search: SearchFor,
    },
    /// The videos of a creator.
    Creator {
        /// Who.
        person: Person,
    },
    /// The videos of a niche.
    Niche {
        /// The ID of the site.
        site: String,
        /// The niche's ID there.
        id: String,
        /// What it is called.
        name: String,
    },
}

/// Everything that is new in a list since the last time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ListView {
    /// How many rows at the start are the same as the last time.
    pub same: u32,
    /// The rows after those.
    pub rows: Vec<VideoRow>,
    /// What to say above them.
    pub above: Vec<Note>,
    /// What to say below them.
    pub below: Vec<Note>,
    /// The words at the end, or nothing.
    pub end: String,
    /// Whether to call [`VideoList::more`] when someone gets close to the end.
    pub waits: bool,
    /// Whether every site answered, so that it can be loaded again.
    pub loaded: bool,
    /// Whose videos they are.
    pub creator: Option<CreatorView>,
    /// The niche that they are from.
    pub niche: Option<NicheView>,
    /// What to show instead of recommendations, if no site has any.
    pub hint: Option<LoginHint>,
    /// What someone can carry on with. Only above recommendations.
    pub unfinished: Vec<Unfinished>,
}

/// A sentence in a list, and what someone can do about it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Note {
    /// What to say.
    pub words: String,
    /// The button beside it.
    pub action: Option<NoteAction>,
}

/// What the button of a [`Note`] does.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum NoteAction {
    /// Call [`VideoList::retry`].
    Retry {
        /// The ID of the site.
        site: String,
    },
    /// Call [`VideoList::show_ai`].
    ShowAi,
    /// Open the page to find niches.
    FindNiches,
    /// Open the page of the site.
    LogIn {
        /// The ID of the site.
        site: String,
    },
}

/// What to say if sites only recommend something to someone who is logged in, and nobody is.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LoginHint {
    /// What is missing.
    pub title: String,
    /// Why.
    pub words: String,
    /// Where someone can log in.
    pub sites: Vec<SiteButton>,
}

/// A button that opens the page of a site.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SiteButton {
    /// The ID of the site.
    pub id: String,
    /// What the button says.
    pub words: String,
}

/// A video that someone can carry on with.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Unfinished {
    /// Which one.
    pub video: VideoRow,
    /// How much is left, in words.
    pub left: Option<String>,
    /// How far, from 0 to 1.
    pub part: f32,
}

/// A list of the start page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HomeTab {
    /// For [`ListKind::Recommended`].
    Recommended,
    /// For [`ListKind::Popular`].
    Popular,
    /// For [`ListKind::Newest`].
    Newest,
}

/// What is above the videos of a creator.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CreatorView {
    /// The ID of the site.
    pub site: String,
    /// Empty until the site answered, if someone came from an address.
    pub name: String,
    /// The address of their picture.
    pub picture: Option<String>,
    /// The site, and how many videos and subscribers they have.
    pub facts: String,
    /// What they say about themselves.
    pub description: Option<String>,
    /// The address to share.
    pub url: Option<String>,
    /// Whether they count as AI.
    pub ai: bool,
    /// Whether someone follows them.
    pub subscribed: bool,
    /// Whether that can be changed. Nobody new can be followed while incognito.
    pub can_subscribe: bool,
}

/// What is above the videos of a niche.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NicheView {
    /// Its name and picture, and whether someone follows it.
    pub row: NicheRow,
    /// What the site says about it.
    pub description: Option<String>,
}

/// A list on a page. Closing it stops everything that it still loads.
#[derive(uniffi::Object)]
pub struct VideoList(Arc<Inner>);

struct Inner {
    core: curiosa_core::Core,
    known: Arc<Known>,
    listener: Arc<dyn Listener>,
    /// The only site to search.
    site: Option<String>,
    state: Mutex<ListState>,
}

struct ListState {
    feed: Feed,
    /// Whether the first row is visible.
    at_top: bool,
    /// By site.
    loading: HashMap<String, Stop>,
    /// What Kotlin has.
    sent: Vec<VideoRow>,
    /// If the site doesn't know about a new subscription.
    told: Option<String>,
    creator: Option<About>,
    /// The site and the niche, and what loads the rest about it.
    niche: Option<(String, Niche, Option<Stop>)>,
    /// What the answers of the sites depended on when it started.
    basis: Basis,
}

/// If any of this changes, the sites can have other videos.
#[derive(PartialEq)]
struct Basis {
    /// How many places each site gets.
    shares: BTreeMap<String, Share>,
    /// What someone set for the plugins.
    plugins: BTreeMap<String, SettingValues>,
    logins: Vec<Login>,
    /// Then nobody is logged in.
    incognito: bool,
}

impl Basis {
    fn of(core: &curiosa_core::Core) -> Self {
        let settings = core.library().settings();
        let logins = log_problem(core.library().logins()).unwrap_or_default();
        let incognito = core.library().incognito();
        Self { shares: settings.shares, plugins: settings.plugins, logins, incognito }
    }
}

struct About {
    creator: SiteCreator,
    details: Option<Creator>,
    _loading: Option<Stop>,
}

#[uniffi::export]
impl Core {
    /// What the start page showed last.
    pub fn home_tab(&self) -> HomeTab {
        match self.core.library().settings().home {
            HomeSection::Recommended => HomeTab::Recommended,
            HomeSection::Popular => HomeTab::Popular,
            HomeSection::Newest => HomeTab::Newest,
        }
    }

    /// Remembers what the start page shows.
    pub fn set_home_tab(&self, tab: HomeTab) -> Result<(), Problem> {
        let section = match tab {
            HomeTab::Recommended => HomeSection::Recommended,
            HomeTab::Popular => HomeSection::Popular,
            HomeTab::Newest => HomeSection::Newest,
        };
        Ok(self.core.library().change_settings(|settings| settings.home = section)?)
    }

    /// Starts a list, and loads its first page.
    pub fn list(&self, kind: ListKind, listener: Arc<dyn Listener>) -> Arc<VideoList> {
        let core = self.core.clone();
        let (what, site) = match kind {
            ListKind::Recommended => (What::Home(HomeSection::Recommended), None),
            ListKind::Popular => (What::Home(HomeSection::Popular), None),
            ListKind::Newest => (What::Home(HomeSection::Newest), None),
            ListKind::Favorites => (What::Favourites, None),
            ListKind::Search { search } => (What::Search(search.search()), search.site),
            ListKind::Creator { person: Person { site, id, name } } => {
                (What::Creator { site, id, name }, None)
            }
            ListKind::Niche { site, id, name } => (What::Niche { site, id, name }, None),
        };
        let feed = new_feed(&core, &what, site.as_ref());
        let niche = match &what {
            What::Niche { site, id, name } => {
                Some((site.clone(), niches::only_named(id.clone(), name.clone()), None))
            }
            _ => None,
        };
        let creator = match what {
            What::Creator { site, id, name } => {
                let item = CreatorItem { id, name, avatar: None, ai: false };
                Some(About { creator: SiteCreator { site, item }, details: None, _loading: None })
            }
            _ => None,
        };
        let state = ListState {
            feed,
            at_top: true,
            loading: HashMap::new(),
            sent: vec![],
            told: None,
            creator,
            niche,
            basis: Basis::of(&core),
        };
        let list = Arc::new(Inner {
            core,
            known: self.known.clone(),
            listener,
            site,
            state: Mutex::new(state),
        });
        list.load_creator();
        list.load_niche();
        list.more();
        Arc::new(VideoList(list))
    }
}

const RECOMMENDED: What = What::Home(HomeSection::Recommended);
/// How many videos to carry on with there are at most.
const UNFINISHED: usize = 5;

/// Whether a site only has this list for someone who is logged in.
fn wants_login(feed: &Feed, error: &CallError) -> bool {
    *feed.what() == RECOMMENDED && matches!(error, CallError::Site(Error::LoginRequired))
}

fn new_feed(core: &curiosa_core::Core, what: &What, site: Option<&String>) -> Feed {
    match site {
        Some(site) => Feed::new(what.clone(), [site.clone()], core.library().clone()),
        None => core.feed(what.clone()),
    }
}

#[uniffi::export]
impl VideoList {
    /// Everything that is new. Only one caller can read a list.
    pub fn read(&self) -> ListView {
        self.0.read()
    }

    /// Loads the next page of every site that has one.
    pub fn more(&self) {
        self.0.more();
        self.0.listener.changed();
    }

    /// Tries a site again that failed.
    pub fn retry(&self, site: String) {
        let request = self.0.state().feed.retry(&site);
        self.0.load(request);
        self.0.listener.changed();
    }

    /// Shows the videos too that were made with AI.
    pub fn show_ai(&self) {
        self.0.state().feed.show_ai();
        self.more();
    }

    /// Say which rows are visible, because these don't move any more.
    pub fn visible(&self, first: u32, last: u32) {
        let mut state = self.0.state();
        state.at_top = first == 0;
        if let Some(video) = state.feed.videos().get(last as usize).cloned() {
            state.feed.shown(&video);
        }
    }

    /// Reads the library again. Call it when the history, the marks or the settings changed.
    pub fn refresh(&self) {
        {
            let mut state = self.0.state();
            let new = new_feed(&self.0.core, state.feed.what(), self.0.site.as_ref());
            let basis = Basis::of(&self.0.core);
            // Someone can have turned a site on or off, or logged in.
            if basis != state.basis
                || !new.sites().map(|(site, _)| site).eq(state.feed.sites().map(|(site, _)| site))
            {
                state.basis = basis;
                state.start_again(new);
            }
            state.feed.refresh();
            if !state.feed.videos().is_empty() {
                // The next page only comes once someone gets there.
                drop(state);
                return self.0.listener.changed();
            }
        }
        self.more();
    }

    /// Asks the sites again for everything.
    pub fn reload(&self) {
        {
            let mut state = self.0.state();
            let what = state.feed.what().clone();
            self.0.core.ask_again(&what);
            state.start_again(new_feed(&self.0.core, &what, self.0.site.as_ref()));
        }
        self.0.load_creator();
        self.0.load_niche();
        self.more();
    }

    /// Marks everything of the creator as made with AI, or as not.
    pub fn mark_creator(&self, ai: bool) {
        let creator = self.0.state().creator.as_ref().map(|about| about.creator.clone());
        if let Some(creator) = creator {
            log_problem(self.0.core.library().mark_ai_creator(&creator, ai));
        }
        self.refresh();
    }

    /// Follows the creator, or stops that. Call [`Subscriptions::check`] after it, because only what
    /// appears after the first check is new.
    ///
    /// [`Subscriptions::check`]: crate::Subscriptions::check
    pub fn subscribe(&self, follow: bool) -> Result<(), Problem> {
        let creator = self.0.state().creator.as_ref().map(|about| about.creator.clone());
        if let Some(creator) = creator {
            let answer = self.0.core.subscribe(&creator, follow)?;
            self.0.state().told = None;
            let list = Arc::downgrade(&self.0);
            // It goes on if someone closes the page.
            crate::run::finish(answer, move |result: Result<(), CallError>| {
                let (Some(list), Err(error)) = (list.upgrade(), result) else { return };
                let site = list.core.site_name(&creator.site);
                list.state().told = Some(words::not_told_subscription(&site, &error));
                list.listener.changed();
            });
        }
        self.0.listener.changed();
        Ok(())
    }
}

impl ListState {
    fn start_again(&mut self, feed: Feed) {
        self.loading.clear();
        (self.feed, self.at_top) = (feed, true);
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, ListState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn more(self: &Arc<Self>) {
        let requests = self.state().feed.more();
        self.load(requests);
    }

    fn load(self: &Arc<Self>, requests: impl IntoIterator<Item = PageRequest>) {
        for request in requests {
            let site = request.site.clone();
            let (core, what) = (self.core.clone(), self.state().feed.what().clone());
            let call = async move { core.page(&what, request).await };
            let list = Arc::downgrade(self);
            let loading = site.clone();
            let stop = load(call, move |result| {
                let Some(list) = list.upgrade() else { return };
                match &result {
                    Ok(page) => log::info!("{site}: page with {} videos", page.items.len()),
                    Err(error) => log::info!("{site}: {}", words::error(&site, error)),
                }
                {
                    let mut state = list.state();
                    let at_top = state.at_top;
                    state.feed.loaded(&site, result.map_err(Arc::new), at_top);
                }
                list.listener.changed();
            });
            self.state().loading.insert(loading, stop);
        }
    }

    fn load_creator(self: &Arc<Self>) {
        let Some(SiteCreator { site, item }) =
            self.state().creator.as_ref().map(|about| about.creator.clone())
        else {
            return;
        };
        let core = self.core.clone();
        let (name, id) = (site.clone(), item.id.clone());
        let call = async move { core.creator(&site, id).await };
        let list = Arc::downgrade(self);
        let stop = load(call, move |result: Result<Creator, CallError>| {
            let Some(list) = list.upgrade() else { return };
            match result {
                Ok(details) => {
                    let mut state = list.state();
                    if let Some(about) = &mut state.creator {
                        // The ID stays the one that the videos were found with.
                        let id = about.creator.item.id.clone();
                        about.creator.item = CreatorItem { id, ..details.item.clone() };
                        about.details = Some(details);
                    }
                    // The site can have said that they are AI.
                    state.feed.refresh();
                }
                // If it matters, loading the videos fails too.
                Err(error) => log::info!("{}", words::error(&name, &error)),
            }
            list.listener.changed();
        });
        if let Some(about) = &mut self.state().creator {
            about._loading = Some(stop);
        }
    }

    fn load_niche(self: &Arc<Self>) {
        let niche =
            self.state().niche.as_ref().map(|(site, niche, _)| (site.clone(), niche.id.clone()));
        let Some((site, id)) = niche else { return };
        let (core, name) = (self.core.clone(), site.clone());
        let call = async move { core.niche(&site, id).await };
        let list = Arc::downgrade(self);
        let stop = load(call, move |result: Result<Niche, CallError>| {
            let Some(list) = list.upgrade() else { return };
            match result {
                Ok(details) => {
                    if let Some((_, niche, _)) = &mut list.state().niche {
                        *niche = Niche { id: niche.id.clone(), ..details };
                    }
                }
                // If it matters, loading the videos fails too.
                Err(error) => log::info!("{}", words::error(&name, &error)),
            }
            list.listener.changed();
        });
        if let Some((_, _, loading)) = &mut self.state().niche {
            *loading = Some(stop);
        }
    }

    fn read(&self) -> ListView {
        let maker = Rows::new(&self.core);
        let mut state = self.state();
        let ListState { feed, sent, creator, niche, told, .. } = &mut *state;
        let rows = feed.videos().iter().map(|video| {
            self.known.add(video);
            maker.row(video)
        });
        let (same, rows) = changed_rows(sent, rows.collect());
        let mut above = self.failures(feed, true);
        if let What::Search(search) = feed.what() {
            let missing = feed.sites().filter_map(|(site, _)| {
                let site = self.core.site(site)?;
                words::missing(&site.info().name, &search.missing(site.info()))
            });
            above.splice(0..0, missing.map(|words| Note { words, action: None }));
        }
        above.extend(told.clone().map(|words| Note { words, action: None }));
        let hidden = if feed.hides_creator() {
            Some(l10n().hidden_ai_creator())
        } else {
            words::hidden_ai(feed.hidden())
        };
        above.extend(hidden.map(|words| Note { words, action: Some(NoteAction::ShowAi) }));
        ListView {
            same,
            rows,
            above,
            below: self.failures(feed, false),
            end: words::feed_end(&self.core, feed),
            waits: feed.waits(),
            loaded: !feed.sites().any(|(_, state)| matches!(state, FeedState::Loading)),
            creator: creator.as_ref().map(|about| self.creator(about)),
            niche: niche.as_ref().map(|(site, niche, _)| NicheView {
                row: NicheRows::new(&self.core).row(site, niche),
                description: niche.description.clone(),
            }),
            hint: self.only_with_login(feed).then(|| self.login_hint(feed)),
            unfinished: if *feed.what() == RECOMMENDED { self.unfinished(&maker) } else { vec![] },
        }
    }

    /// Whether no site has recommendations without a login.
    fn only_with_login(&self, feed: &Feed) -> bool {
        feed.sites().next().is_some()
            && feed.sites().all(|(_, state)| match state {
                FeedState::Failed(error) => wants_login(feed, error),
                _ => false,
            })
    }

    fn login_hint(&self, feed: &Feed) -> LoginHint {
        let words = l10n().no_recommendations();
        let (title, words) = words::split(&words);
        let sites = feed.sites().map(|(id, _)| SiteButton {
            id: id.into(),
            words: l10n().log_in_to(self.core.site_name(id)),
        });
        LoginHint { title: title.into(), words: words.into(), sites: sites.collect() }
    }

    /// The last videos that someone did not finish.
    fn unfinished(&self, maker: &Rows) -> Vec<Unfinished> {
        let videos = log_problem(self.core.library().unfinished(None));
        let videos = videos.into_iter().flat_map(|page| page.rows);
        let videos = videos.filter(|watched| !watched.gone).take(UNFINISHED);
        let rows = videos.map(|watched| {
            let video = Arc::new(watched.video);
            self.known.add_from_library(&video);
            let length = video.item.duration.map(|length| Duration::from_secs(length.into()));
            let position = watched.progress.position;
            let left = length.map(|length| words::length(length.saturating_sub(position)));
            Unfinished {
                video: maker.row(&video),
                left: left.map(|left| l10n().time_left(left)),
                part: words::watched(&video.item, &watched.progress).0,
            }
        });
        rows.collect()
    }

    /// Problems with the `first` page of a site, or with later ones.
    fn failures(&self, feed: &Feed, first: bool) -> Vec<Note> {
        if first && self.only_with_login(feed) {
            // It says so for all of them.
            return vec![];
        }
        let failed = feed.sites().filter_map(|(site, state)| match state {
            // Trying again doesn't help with that.
            FeedState::Failed(error) if first && wants_login(feed, error) => {
                let words = words::recommends_with_login(&self.core.site_name(site));
                Some(Note { words, action: Some(NoteAction::LogIn { site: site.into() }) })
            }
            FeedState::Failed(error) if feed.failed_first(site) == first => Some(Note {
                words: words::error(&self.core.site_name(site), error),
                action: Some(NoteAction::Retry { site: site.into() }),
            }),
            _ => None,
        });
        failed.collect()
    }

    fn creator(&self, about: &About) -> CreatorView {
        let About { creator: SiteCreator { site, item }, details, .. } = about;
        let details = details.as_ref();
        let facts = words::about_creator(
            &self.core.site_name(site),
            details.and_then(|details| details.videos),
            details.and_then(|details| details.subscribers),
        );
        let subscribed = is_followed(&self.core, site, &item.id);
        CreatorView {
            site: site.clone(),
            name: item.name.clone(),
            picture: item.avatar.clone(),
            facts,
            description: details.and_then(|details| details.description.clone()),
            url: details.map(|details| details.url.clone()),
            ai: self.core.library().is_ai_creator(site, item),
            subscribed,
            can_subscribe: subscribed || !self.core.library().incognito(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Changes};

    fn search(words: &str) -> ListKind {
        ListKind::Search { search: SearchFor { words: words.into(), ..SearchFor::default() } }
    }

    /// Waits until everything is loaded. Keeps the rows as Kotlin does.
    fn wait(changes: &Changes, list: &VideoList, rows: &mut Vec<VideoRow>) -> ListView {
        changes.wait(|| {
            let view = list.read();
            rows.truncate(view.same as usize);
            rows.extend(view.rows.iter().cloned());
            view.loaded.then_some(view)
        })
    }

    #[test]
    fn a_list_grows_and_sends_only_what_is_new() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(ListKind::Popular, changes.listener());
        let mut rows = vec![];
        let first = wait(&changes, &list, &mut rows);
        assert_eq!(rows.len(), 24);
        assert!(first.waits && first.above.is_empty());
        assert_eq!(rows[0].facts, "Ann of Alpha, Alpha");
        assert_eq!(rows[1].facts, "Ann of Beta, Beta");

        list.visible(20, 23);
        list.more();
        assert_eq!(list.read().end, "Loading Alpha and Beta…");
        let before = rows.clone();
        wait(&changes, &list, &mut rows);
        assert_eq!(rows.len(), 48);
        assert_eq!(rows[..24], before);
        assert_eq!(list.read().same, 48);
    }

    #[test]
    fn a_site_that_fails_can_be_tried_again() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(search("blocked"), changes.listener());
        let mut rows = vec![];
        let view = wait(&changes, &list, &mut rows);
        assert_eq!(rows.len(), 12);
        let [note] = &view.above[..] else { panic!("{:?}", view.above) };
        assert!(note.words.starts_with("Beta wants to verify your age"), "{}", note.words);
        assert_eq!(note.action, Some(NoteAction::Retry { site: "beta".into() }));
        list.retry("beta".into());
        assert!(!list.read().loaded);
    }

    #[test]
    fn changing_a_site_starts_the_list_again() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(ListKind::Popular, changes.listener());
        let mut rows = vec![];
        wait(&changes, &list, &mut rows);
        let mut settings = core.settings();
        settings.sites[1].on = false;
        core.change_settings(settings).unwrap();
        list.refresh();
        wait(&changes, &list, &mut rows);
        assert_eq!(rows.len(), 12);
        // Only a new start is at the top again. It may be loaded already when this looks.
        list.visible(1, 1);
        list.reload();
        assert!(list.0.state().at_top);
        wait(&changes, &list, &mut rows);
        let mut settings = core.settings();
        settings.sites[0].share = crate::core::Share::More;
        core.change_settings(settings.clone()).unwrap();
        assert_eq!(core.settings(), settings);
        list.visible(1, 1);
        list.refresh();
        assert!(list.0.state().at_top);
    }

    #[test]
    fn a_panic_is_an_error_of_the_list() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(search("panic"), changes.listener());
        let mut rows = vec![];
        let view = wait(&changes, &list, &mut rows);
        assert!(view.above[0].words.contains("a bug in Curiosa"), "{:?}", view.above);
        assert_eq!(rows.len(), 12, "the other site still works");
    }

    #[test]
    fn hides_what_was_made_with_ai() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(search("robots"), changes.listener());
        let mut rows = vec![];
        let view = wait(&changes, &list, &mut rows);
        assert_eq!(rows.len(), 12);
        assert_eq!(view.above[0].words, "12 AI videos are hidden.");
        assert_eq!(view.above[0].action, Some(NoteAction::ShowAi));
        list.show_ai();
        assert!(list.read().above.is_empty());
    }

    #[test]
    fn a_creator_has_a_head() {
        let core = made_up::core();
        let changes = Changes::default();
        let person = Person { site: "alpha".into(), id: "ann".into(), name: String::new() };
        let list = core.list(ListKind::Creator { person }, changes.listener());
        let creator = changes.wait(|| {
            let view = list.read();
            view.creator.filter(|creator| view.loaded && !creator.name.is_empty())
        });
        assert_eq!(creator.name, "Ann of Alpha");
        assert_eq!(creator.facts, "On Alpha, 36 videos, 212K subscribers there");
        list.mark_creator(true);
        let view = list.read();
        assert_eq!(view.above[0].words, l10n().hidden_ai_creator());
        assert!(view.creator.unwrap().ai);
    }

    #[test]
    fn says_who_only_recommends_with_a_login() {
        let core = made_up::core();
        let page = core.site_page("gamma".into(), Changes::default().listener());
        let words = "gamma.test".into();
        page.change("server".into(), crate::SettingEntry::Words { words }).unwrap();
        let changes = Changes::default();
        let list = core.list(ListKind::Recommended, changes.listener());
        let mut rows = vec![];
        let view = wait(&changes, &list, &mut rows);
        assert_eq!(view.above[0].action, Some(NoteAction::LogIn { site: "gamma".into() }));
        assert!(view.hint.is_none() && rows.len() == 24);

        let mut settings = core.settings();
        for site in &mut settings.sites[..2] {
            site.on = false;
        }
        core.change_settings(settings).unwrap();
        list.refresh();
        let view = wait(&changes, &list, &mut rows);
        let hint = view.hint.unwrap();
        assert_eq!(hint.title, "No recommendations yet.");
        assert_eq!(hint.sites[0].words, "Log in to Gamma");
        assert!(view.above.is_empty());
    }

    #[tokio::test]
    async fn remembers_what_someone_did_not_finish() {
        let core = made_up::core();
        let item = made_up::item("alpha", "popular", 0);
        let video = Arc::new(curiosa_core::SiteVideo { site: "alpha".into(), item });
        // The library doesn't have the preview, but the site's list does.
        core.known.add(&video);
        core.core.library().open_video(&video).unwrap();
        let (at, length) = (Duration::from_secs(10), Some(Duration::from_secs(20)));
        core.core.library().watched_to("alpha", &video.item.id, at, length).unwrap();
        let list = core.list(ListKind::Recommended, Changes::default().listener());
        let unfinished = list.read().unfinished;
        assert_eq!(unfinished[0].part, 0.5);
        let preview = core.preview("alpha".into(), video.item.id.clone()).await.unwrap();
        let Some(crate::Preview::Video { headers, .. }) = preview else { panic!("no video") };
        assert_eq!(headers["Referer"], "https://alpha.test/");
        core.set_home_tab(HomeTab::Newest).unwrap();
        assert_eq!(core.home_tab(), HomeTab::Newest);
    }
}
