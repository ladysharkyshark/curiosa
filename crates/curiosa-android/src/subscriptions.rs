//! The page with new videos of the creators that someone follows, and the checks that find them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::{
    CHECK, CHECK_NOW, Checked, Cursor, HidingList, LibraryError, Look, NewVideo, SiteCreator,
    Subscription, l10n, words,
};
use futures_util::StreamExt;
use tokio::task::JoinSet;

use crate::core::{Core, Problem};
use crate::known::{Known, Person, Rows, VideoRow};
use crate::niches::{NicheRow, NicheRows};
use crate::run::{Listener, changed_rows, enter, log_problem};

/// Everything that is new on the page since the last time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SubscriptionsView {
    /// How many rows at the start are the same as the last time.
    pub same: u32,
    /// The rows after those. New ones are before those that someone has seen.
    pub rows: Vec<NewRow>,
    /// Whether to call [`Subscriptions::more`] when someone gets close to the end.
    pub waits: bool,
    /// Everyone that someone follows, by name.
    pub creators: Vec<Followed>,
    /// Such as `3 creators`.
    pub creators_title: String,
    /// The niches that someone follows, by name.
    pub niches: Vec<NicheRow>,
    /// Such as `3 niches`.
    pub niches_title: String,
    /// Whether some site has niches to follow.
    pub has_niches: bool,
    /// How many videos are new, also those that are not in the rows yet.
    pub new: u32,
    /// The same in words.
    pub new_title: String,
    /// Says how many are hidden, because they were made with AI.
    pub hidden: Option<String>,
    /// What could not be checked, and which sites are left alone for a while.
    pub notes: Vec<String>,
    /// Goes up when a check found something that other lists show too.
    pub finds: u32,
}

/// A video of someone's subscriptions.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NewRow {
    /// Which one.
    pub video: VideoRow,
    /// Whether nobody opened it here, or marked it as seen.
    pub is_new: bool,
}

/// A creator that someone follows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Followed {
    /// Who.
    pub person: Person,
    /// The address of their picture.
    pub picture: Option<String>,
    /// What the site is called.
    pub site_name: String,
    /// How many videos are new.
    pub new: u32,
}

/// Whom someone follows. There is one of these for the whole app, and it checks for new videos.
#[derive(uniffi::Object)]
pub struct Subscriptions(Arc<Inner>);

struct Inner {
    core: curiosa_core::Core,
    known: Arc<Known>,
    listener: Arc<dyn Listener>,
    state: Mutex<PageState>,
    checks: Mutex<JoinSet<()>>,
}

#[derive(Default)]
struct PageState {
    creators: Vec<Subscription>,
    rows: Vec<NewVideo>,
    next: Option<Cursor>,
    sent: Vec<NewRow>,
    /// The last thing that could not be checked.
    problem: Option<String>,
    finds: u32,
}

#[uniffi::export]
impl Core {
    /// Reads the subscriptions. Looks for nothing new yet.
    pub fn subscriptions(&self, listener: Arc<dyn Listener>) -> Arc<Subscriptions> {
        let inner = Inner {
            core: self.core.clone(),
            known: self.known.clone(),
            listener,
            state: Mutex::default(),
            checks: Mutex::default(),
        };
        inner.refresh();
        Arc::new(Subscriptions(Arc::new(inner)))
    }
}

#[uniffi::export]
impl Subscriptions {
    /// Everything that is new. Only one caller can read it.
    pub fn read(&self) -> SubscriptionsView {
        self.0.read()
    }

    /// Reads the library again, at least as much as there was.
    pub fn refresh(&self) {
        self.0.refresh();
        self.0.listener.changed();
    }

    /// Reads more of it.
    pub fn more(&self) {
        let mut state = self.0.state();
        if state.next.is_some() {
            self.0.load(&mut state);
        }
        drop(state);
        self.0.listener.changed();
    }

    /// Marks all videos as seen.
    pub fn mark_all_seen(&self) -> Result<(), Problem> {
        self.0.core.library().mark_all_seen(None)?;
        self.refresh();
        Ok(())
    }

    /// Looks for new videos of creators that were not checked for some hours. Call it when the app opens,
    /// once in an hour, and after someone subscribed.
    pub fn check(&self) {
        self.0.check(CHECK);
    }

    /// The same with fewer hours, for when someone opens the page.
    pub fn check_now(&self) {
        self.0.state().problem = None;
        // Tests can't wait for hours.
        let age = if cfg!(feature = "made-up") { std::time::Duration::ZERO } else { CHECK_NOW };
        self.0.check(age);
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, PageState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(self: &Arc<Self>, age: std::time::Duration) {
        // Not possible while incognito.
        let Ok(mut found) = self.core.check_subscriptions(age) else { return };
        let page = Arc::downgrade(self);
        let _tokio = enter();
        let mut checks = self.checks.lock().unwrap_or_else(PoisonError::into_inner);
        while checks.try_join_next().is_some() {}
        checks.spawn(async move {
            while let Some(checked) = found.next().await {
                let Some(page) = page.upgrade() else { return };
                page.checked(&checked);
            }
        });
    }

    fn checked(&self, Checked { site, what, result }: &Checked) {
        match result {
            Ok(0) => return,
            Ok(new) => {
                log::info!("{site}: {new} {}", what.finds());
                if matches!(what, Look::WatchHistory | Look::AiVideos) {
                    self.state().finds += 1;
                }
                self.refresh();
            }
            Err(error) => {
                log::info!("{site}: could not check {}: {error}", what.name());
                if *what != Look::AiVideos {
                    let why = words::not_checked(&self.core.site_name(site), what, error);
                    self.state().problem = Some(why);
                }
            }
        }
        self.listener.changed();
    }

    fn refresh(&self) {
        let mut state = self.state();
        state.creators = log_problem(self.core.library().subscriptions()).unwrap_or_default();
        let count = state.rows.len();
        state.rows.clear();
        state.next = None;
        self.load(&mut state);
        while state.rows.len() < count && state.next.is_some() {
            self.load(&mut state);
        }
    }

    fn load(&self, state: &mut PageState) {
        let page = self.core.library().new_videos(None, state.next.take());
        if let Some(page) = log_problem(page) {
            state.rows.extend(page.rows.into_iter().filter(|row| !row.gone));
            state.next = page.next;
        }
    }

    fn read(&self) -> SubscriptionsView {
        let maker = Rows::new(&self.core);
        let library = self.core.library();
        let hidden = log_problem(library.hidden_in(HidingList::NewVideos)).unwrap_or(0);
        let mut state = self.state();
        let (new, seen): (Vec<_>, Vec<_>) = state.rows.iter().partition(|row| row.new);
        let rows = new.into_iter().chain(seen).map(|NewVideo { video, new, .. }| {
            let video = Arc::new(video.clone());
            self.known.add_from_library(&video);
            NewRow { video: maker.row(&video), is_new: *new }
        });
        let rows = rows.collect();
        let (same, rows) = changed_rows(&mut state.sent, rows);
        let creators = state.creators.iter().map(|Subscription { creator, new, .. }| Followed {
            person: Person::new(&creator.site, &creator.item),
            picture: creator.item.avatar.clone(),
            site_name: self.core.site_name(&creator.site),
            new: *new,
        });
        let new = state.creators.iter().map(|creator| creator.new).sum();
        let niches = log_problem(library.followed_niches()).unwrap_or_default();
        let niche_rows = NicheRows::new(&self.core);
        let niches = niches.iter().map(|niche| niche_rows.row(&niche.site, &niche.item));
        let niches: Vec<_> = niches.collect();
        SubscriptionsView {
            same,
            rows,
            waits: state.next.is_some(),
            creators: creators.collect(),
            creators_title: l10n().creators(state.creators.len()),
            niches_title: l10n().niche_count(niches.len()),
            niches,
            has_niches: !self.core.sites_with_niches().is_empty(),
            new,
            new_title: if new == 0 { l10n().nothing_new() } else { l10n().new_videos(new) },
            hidden: words::hidden_ai(hidden as usize),
            notes: state.problem.iter().cloned().chain(words::breaks(&self.core)).collect(),
            finds: state.finds,
        }
    }
}

/// Follows a creator, or stops that.
pub fn follow(
    core: &curiosa_core::Core,
    creator: &SiteCreator,
    follow: bool,
) -> Result<(), LibraryError> {
    if follow {
        core.library().subscribe(creator)
    } else {
        core.library().unsubscribe(&creator.site, &creator.item.id)
    }
}

pub fn is_followed(core: &curiosa_core::Core, site: &str, creator: &str) -> bool {
    log_problem(core.library().is_subscribed(site, creator)).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::ListKind;
    use crate::made_up::{self, Changes};

    fn bea() -> Person {
        Person { site: "beta".into(), id: "bea".into(), name: "Bea".into() }
    }

    #[test]
    fn finds_new_videos_of_creators() {
        let core = made_up::core();
        let changes = Changes::default();
        let page = core.subscriptions(changes.listener());
        assert!(page.read().creators.is_empty());

        let list = core.list(ListKind::Creator { person: bea() }, Changes::default().listener());
        list.subscribe(true).unwrap();
        assert!(list.read().creator.unwrap().subscribed);
        page.refresh();
        let checked = || {
            let subscriptions = core.core.library().subscriptions().unwrap();
            subscriptions.iter().any(|creator| creator.checked.is_some()).then_some(())
        };
        page.check();
        while checked().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let view = page.read();
        assert_eq!((view.creators.len(), view.new), (1, 0), "what was there before isn't new");
        assert_eq!(view.creators_title, "1 creator");
        assert_eq!(view.new_title, "Nothing new");

        // The site has another one then. The core waits in between, and counts in whole seconds.
        std::thread::sleep(std::time::Duration::from_millis(1_100));
        page.0.check(std::time::Duration::ZERO);
        let view = changes.wait(|| Some(page.read()).filter(|view| view.new > 0));
        assert_eq!(view.new_title, "1 new");
        assert!(view.rows[0].is_new && view.notes.is_empty());
        page.mark_all_seen().unwrap();
        let view = page.read();
        assert_eq!((view.new, view.rows.len(), view.rows[0].is_new), (0, 1, false));

        list.subscribe(false).unwrap();
        page.refresh();
        assert!(page.read().creators.is_empty());
    }
}
