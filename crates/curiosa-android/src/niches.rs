//! Niches: subjects that someone can follow. Shorts takes videos from them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::types::{Niche, NichePage};
use curiosa_core::{Answer, CallError, FeedState, LibraryError, PageRequest, SiteNiche, words};

use crate::core::{Core, Problem};
use crate::list::{Note, NoteAction};
use crate::run::{Listener, Stop, load, log_problem};

/// A niche in a list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NicheRow {
    /// The ID of the site.
    pub site: String,
    /// The niche's ID there.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The address of its picture.
    pub picture: Option<String>,
    /// The site, and how many members and videos it has.
    pub facts: String,
    /// Whether someone follows it.
    pub followed: bool,
    /// Whether that can be changed. Nothing new can be followed while incognito.
    pub can_follow: bool,
}

/// Makes rows from niches.
pub struct NicheRows<'a> {
    core: &'a curiosa_core::Core,
    followed: HashSet<(String, String)>,
    keeps: bool,
}

impl<'a> NicheRows<'a> {
    pub fn new(core: &'a curiosa_core::Core) -> Self {
        let followed = log_problem(core.library().followed_niches()).unwrap_or_default();
        let followed = followed.into_iter().map(|niche| (niche.site, niche.item.id)).collect();
        Self { core, followed, keeps: !core.library().incognito() }
    }

    pub fn row(&self, site: &str, item: &Niche) -> NicheRow {
        let followed = self.followed.contains(&(site.to_owned(), item.id.clone()));
        NicheRow {
            site: site.into(),
            id: item.id.clone(),
            name: item.name.clone(),
            picture: item.picture.clone(),
            facts: words::about_niche(&self.core.site_name(site), item),
            followed,
            can_follow: self.keeps || followed,
        }
    }
}

/// All that is known of a niche before its site is asked.
pub fn only_named(id: String, name: String) -> Niche {
    Niche { id, name, description: None, picture: None, members: None, videos: None }
}

/// Whether someone follows none, but could.
pub fn invites(core: &curiosa_core::Core) -> bool {
    let library = core.library();
    let followed = log_problem(library.followed_niches()).unwrap_or_default();
    followed.is_empty() && !library.incognito() && !core.sites_with_niches().is_empty()
}

/// The niches that were found so far.
#[derive(Clone, Debug, uniffi::Record)]
pub struct NichesView {
    /// In the order of the sites.
    pub rows: Vec<NicheRow>,
    /// Which sites failed.
    pub notes: Vec<Note>,
    /// What to say after them.
    pub end: String,
    /// Whether to call [`NicheSearch::more`] when someone gets close to the end.
    pub waits: bool,
}

/// Where someone finds niches. Closing it stops everything that it still loads.
#[derive(uniffi::Object)]
pub struct NicheSearch(Arc<Inner>);

struct Inner {
    core: curiosa_core::Core,
    listener: Arc<dyn Listener>,
    state: Mutex<SearchState>,
}

struct SearchState {
    list: curiosa_core::NicheList,
    /// By site.
    loading: HashMap<String, Stop>,
    searches: u32,
}

#[uniffi::export]
impl Core {
    /// Starts a search for niches, with all that there are.
    pub fn find_niches(&self, listener: Arc<dyn Listener>) -> Arc<NicheSearch> {
        let list = self.core.niche_list("");
        let state = SearchState { list, loading: HashMap::new(), searches: 0 };
        let search = Inner { core: self.core.clone(), listener, state: Mutex::new(state) };
        let search = NicheSearch(Arc::new(search));
        search.more();
        Arc::new(search)
    }

    /// Follows a niche, or stops that.
    pub fn follow_niche(&self, niche: NicheRow, follow: bool) -> Result<(), Problem> {
        let site = self.core.site_name(&niche.site);
        let answer = self::follow(&self.core, niche, follow)?;
        crate::run::finish(answer, move |result: Result<(), CallError>| {
            if let Err(error) = result {
                log::warn!("{}", words::not_told_subscription(&site, &error));
            }
        });
        Ok(())
    }
}

/// The answer tells the site, if someone wants that.
pub fn follow(
    core: &curiosa_core::Core,
    niche: NicheRow,
    follow: bool,
) -> Result<Answer<'static, ()>, LibraryError> {
    let NicheRow { site, id, name, picture, .. } = niche;
    let item = Niche { picture, ..only_named(id, name) };
    core.follow_niche(&SiteNiche { site, item }, follow)
}

#[uniffi::export]
impl NicheSearch {
    /// Everything so far.
    pub fn read(&self) -> NichesView {
        let core = &self.0.core;
        let maker = NicheRows::new(core);
        let state = self.0.state();
        let list = &state.list;
        let notes = list.sites().filter_map(|(site, state)| match state {
            FeedState::Failed(error) => Some(Note {
                words: words::error(&core.site_name(site), error),
                action: Some(NoteAction::Retry { site: site.into() }),
            }),
            _ => None,
        });
        NichesView {
            rows: list.niches().iter().map(|niche| maker.row(&niche.site, &niche.item)).collect(),
            notes: notes.collect(),
            end: words::niches_end(core, list),
            waits: list.sites().any(|(_, state)| matches!(state, FeedState::More)),
        }
    }

    /// Searches for something else, or shows all if there are no words.
    pub fn search(&self, words: String) {
        {
            let mut state = self.0.state();
            state.loading.clear();
            state.searches += 1;
            state.list = self.0.core.niche_list(&words);
        }
        self.more();
    }

    /// Loads the next page of every site that has one.
    pub fn more(&self) {
        let requests = self.0.state().list.more();
        self.0.load(requests);
        self.0.listener.changed();
    }

    /// Tries a site again that failed.
    pub fn retry(&self, site: String) {
        let request = self.0.state().list.retry(&site);
        self.0.load(request);
        self.0.listener.changed();
    }

    /// Reads the library again. Call it when someone followed something elsewhere.
    pub fn refresh(&self) {
        self.0.listener.changed();
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, SearchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(self: &Arc<Self>, requests: impl IntoIterator<Item = PageRequest>) {
        for request in requests {
            let site = request.site.clone();
            let (core, words, searches) = {
                let state = self.state();
                (self.core.clone(), state.list.words().map(str::to_owned), state.searches)
            };
            let call = async move { core.niches(words.as_deref(), request).await };
            let search = Arc::downgrade(self);
            let loading = site.clone();
            let stop = load(call, move |result: Result<NichePage, CallError>| {
                let Some(search) = search.upgrade() else { return };
                match &result {
                    Ok(page) => log::info!("{site}: page with {} niches", page.items.len()),
                    Err(error) => log::info!("{site}: {}", words::error(&site, error)),
                }
                {
                    let mut state = search.state();
                    // Perhaps it is the answer to the words before.
                    if state.searches != searches {
                        return;
                    }
                    state.list.loaded(&site, result.map_err(Arc::new));
                }
                search.listener.changed();
            });
            self.state().loading.insert(loading, stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::list::{ListKind, NoteAction};
    use crate::made_up::{self, Changes};
    use crate::watch::State;

    #[test]
    fn finds_and_follows_niches() {
        let core = made_up::core();
        let changes = Changes::default();
        let shorts = core.shorts(changes.listener());
        let invites = || {
            let notes = shorts.read().notes;
            notes.iter().any(|note| note.action == Some(NoteAction::FindNiches))
        };
        assert!(invites());

        let search = core.find_niches(changes.listener());
        let all = changes.wait(|| Some(search.read()).filter(|view| !view.rows.is_empty()));
        search.search("  night ".into());
        let found = changes.wait(|| Some(search.read()).filter(|view| !view.rows.is_empty()));
        assert!(found.rows.len() < all.rows.len());
        let [niche] = &found.rows[..] else { panic!("{:?}", found.rows) };
        assert!(!niche.followed && niche.can_follow);

        core.follow_niche(niche.clone(), true).unwrap();
        assert!(search.read().rows[0].followed);
        shorts.resume();
        assert!(!invites());
        let subscriptions = core.subscriptions(changes.listener()).read();
        assert!(subscriptions.has_niches);
        assert_eq!(subscriptions.niches_title, "1 niche");
        assert_eq!(subscriptions.niches[0].name, niche.name);

        let (site, id, name) = (niche.site.clone(), niche.id.clone(), niche.name.clone());
        let list = core.list(ListKind::Niche { site, id, name }, changes.listener());
        let view = changes.wait(|| {
            let view = list.read();
            view.niche.filter(|niche| niche.description.is_some())
        });
        assert!(view.row.followed);
        assert!(view.row.facts.contains("members"), "{}", view.row.facts);

        core.follow_niche(niche.clone(), false).unwrap();
        assert!(!list.read().niche.unwrap().row.followed);
    }

    #[test]
    fn a_short_names_its_niches() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.shorts(changes.listener());
        let row = changes.wait(|| {
            let rows = list.read().rows;
            rows.into_iter().find(|row| row.site == "alpha")
        });
        let watch = list.show(row.site, row.id, changes.listener());
        let view = changes.wait(|| Some(watch.read()).filter(|view| view.state == State::Ready));
        assert_eq!(view.niches.len(), 2);
        core.follow_niche(view.niches[0].clone(), true).unwrap();
        let niches = watch.read().niches;
        assert!(niches[0].followed && !niches[1].followed);
    }
}
