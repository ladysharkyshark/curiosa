//! A list of videos that goes on as someone scrolls: the start page, search results, or a creator.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::types::{Creator, CreatorItem, Error, HomeSection};
use curiosa_core::{
    CallError, Feed, FeedState, Login, PageRequest, SettingValues, Share, SiteCreator, What, l10n,
    words,
};

use crate::core::{Core, Problem};
use crate::known::{Known, Person, Rows, VideoRow};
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
    creator: Option<About>,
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
}

impl Basis {
    fn of(core: &curiosa_core::Core) -> Self {
        let settings = core.library().settings();
        let logins = log_problem(core.library().logins()).unwrap_or_default();
        Self { shares: settings.shares, plugins: settings.plugins, logins }
    }
}

struct About {
    creator: SiteCreator,
    details: Option<Creator>,
    _loading: Option<Stop>,
}

#[uniffi::export]
impl Core {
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
        };
        let feed = new_feed(&core, &what, site.as_ref());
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
            creator,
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
        list.more();
        Arc::new(VideoList(list))
    }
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
            crate::subscriptions::follow(&self.0.core, &creator, follow)?;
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

    fn read(&self) -> ListView {
        let maker = Rows::new(&self.core);
        let mut state = self.state();
        let ListState { feed, sent, creator, .. } = &mut *state;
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
        }
    }

    /// Problems with the `first` page of a site, or with later ones.
    fn failures(&self, feed: &Feed, first: bool) -> Vec<Note> {
        let is_recommended = *feed.what() == What::Home(HomeSection::Recommended);
        let failed = feed.sites().filter_map(|(site, state)| match state {
            // Trying again doesn't help with that.
            FeedState::Failed(error)
                if first
                    && is_recommended
                    && matches!(**error, CallError::Site(Error::LoginRequired)) =>
            {
                let words = words::recommends_with_login(&self.core.site_name(site));
                Some(Note { words, action: None })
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
}
