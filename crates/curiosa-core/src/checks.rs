//! Looking for new videos of subscriptions, slowly enough that the sites don't mind.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::stream::{Stream, select_all, unfold};
use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, sleep_until};

use crate::core::log_problem;
use crate::library::Question;
use crate::library::Subscription;
use crate::types::{Block, Error, Features, RequestError, Timestamp};
use crate::{CallError, Core, LibraryError, Site, SiteCreator};

/// Between two creators of the same site. PornHub refused everything after some dozens of them at
/// once.
const PAUSE: Duration = Duration::from_secs(10);
/// The same, if the site has a list of the new videos of everyone. Then nobody waits for these checks.
const LONG_PAUSE: Duration = Duration::from_secs(60);
/// How often to check a creator whose videos are in that list, in case that it misses some.
const RARELY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How many pages of that list to read, if a lot is new.
const FEED_PAGES: usize = 3;
/// How many pages of what someone watched on the site to read the first time. Later, usually one.
const HISTORY_PAGES: usize = 50;
/// How often to read a site's list of videos that were made with AI, and at most how many pages.
const AI_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
const AI_PAGES: usize = 10;
/// How long a site is left alone after someone opened something on it.
const QUIET: Duration = Duration::from_secs(5);

/// How often to look for new videos of the creators that someone follows.
pub const CHECK: Duration = Duration::from_secs(12 * 60 * 60);
/// The same when someone opens the page with them.
pub const CHECK_NOW: Duration = Duration::from_secs(3 * 60 * 60);
/// How often an app that is open should call [`Core::check_subscriptions`] with [`CHECK`].
pub const CHECK_AGAIN: Duration = Duration::from_secs(60 * 60);

/// What [`Core::check_subscriptions`] found with one look.
#[derive(Debug)]
pub struct Checked {
    /// The ID of the site.
    pub site: String,
    /// What it looked at.
    pub what: Look,
    /// How many videos are new, or newly known as watched or as made with AI.
    pub result: Result<u32, CallError>,
}

/// What [`Core::check_subscriptions`] looks at.
#[derive(Debug, PartialEq)]
pub enum Look {
    /// The videos of a creator.
    Creator(SiteCreator),
    /// The site's list of the new videos of everyone.
    NewVideos,
    /// What someone watched on the site itself.
    WatchHistory,
    /// The site's list of videos that were made with AI.
    AiVideos,
}

impl Look {
    /// What it looked at, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Creator(_) => "a creator",
            Self::NewVideos => "the new videos",
            Self::WatchHistory => "what was watched on the site",
            Self::AiVideos => "which videos were made with AI",
        }
    }

    /// What it finds, for the log.
    pub fn finds(&self) -> &'static str {
        match self {
            Self::Creator(_) | Self::NewVideos => "new videos",
            Self::WatchHistory => "more videos that were watched on the site",
            Self::AiVideos => "more videos that were made with AI",
        }
    }
}

/// What to look at next.
enum Next {
    /// The site's list of the new videos of everyone.
    Feed,
    /// What someone watched on the site.
    History,
    /// The videos that the site says were made with AI.
    Ai,
    Creator(SiteCreator),
}

/// When a site was asked for something.
#[derive(Default)]
pub(crate) struct Pace {
    /// By a person.
    opened: Mutex<Option<Instant>>,
    /// Look for the creators that were last checked before this.
    before: Mutex<Timestamp>,
    /// By a check. Only one runs at a time.
    checked: Arc<tokio::sync::Mutex<Option<Instant>>>,
}

/// By the ID of the site. They stay when its plugin is exchanged.
#[derive(Default)]
pub(crate) struct Paces(Mutex<HashMap<String, Arc<Pace>>>);

impl Paces {
    fn get(&self, site: &str) -> Arc<Pace> {
        lock(&self.0).entry(site.into()).or_default().clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the site has had enough of us, and not only of this request.
fn is_refusal(error: &CallError) -> bool {
    use Error::{Blocked, Request};
    matches!(
        error,
        CallError::Site(Request(RequestError::Status(403 | 429 | 503)) | Blocked(Block::Challenge))
    )
}

/// Whether other creators of the site can still work.
fn is_about_one_creator(error: &CallError) -> bool {
    use Error::{Blocked, LoginRequired, NotFound, PremiumRequired, SiteChanged, Unsupported};
    matches!(
        error,
        CallError::Site(
            Unsupported
                | NotFound
                | SiteChanged(_)
                | LoginRequired
                | PremiumRequired
                | Blocked(Block::Region)
        )
    )
}

/// Whether the creators of the site can still be checked one by one after its list of new videos
/// failed. Their pages also work without a login.
fn is_about_one_list(error: &CallError) -> bool {
    is_about_one_creator(error) || matches!(error, CallError::LoginExpired)
}

/// Whether a site is nowhere but in Shorts. Someone can follow thousands of creators there, to say what
/// they like and not to see everything of them. So they aren't in the list of subscriptions, and
/// nobody looks for their new videos.
fn is_only_in_shorts(site: &dyn Site) -> bool {
    let elsewhere = Features::RECOMMENDED | Features::POPULAR | Features::NEWEST | Features::SEARCH;
    let features = site.info().features;
    features.contains(Features::SHORTS) && !features.intersects(elsewhere)
}

impl Core {
    /// Everyone to show in a list of subscriptions, by name. Without those of sites that are only in
    /// Shorts, where someone can follow thousands. Shorts has videos of them.
    pub fn followed_creators(&self) -> Result<Vec<Subscription>, LibraryError> {
        let sites = self.sites().into_iter().filter(|site| is_only_in_shorts(&**site));
        let left_out: Vec<_> = sites.map(|site| site.info().id.clone()).collect();
        let mut all = self.library().subscriptions()?;
        all.retain(|followed| !left_out.contains(&followed.creator.site));
        Ok(all)
    }

    /// Looks for new videos of the creators that were not checked for this long, and returns what it
    /// finds one by one. It is saved right away.
    ///
    /// If someone is logged in to a site that has a list of the new videos of everyone they follow, it
    /// reads that instead, and only checks the creators in it once a week.
    ///
    /// It leaves out the creators that aren't in [`followed_creators`](Self::followed_creators).
    ///
    /// It also reads which videos someone watched on the sites that have a history, see
    /// [`Library::seen`](crate::Library::seen). And once a day, it reads the newest pages of the lists
    /// of videos that were made with AI, if those are hidden.
    ///
    /// This takes long, because it only asks each site once in some seconds, and what someone opens
    /// goes first. Dropping it stops it. If a site is being checked already, that check goes on with
    /// these creators instead. When a site refuses something, it gets a break, see
    /// [`Library::break_until`](crate::Library::break_until).
    ///
    /// Fails if the library is incognito.
    pub fn check_subscriptions(
        &self,
        age: Duration,
    ) -> Result<Pin<Box<dyn Stream<Item = Checked> + Send>>, LibraryError> {
        let library = self.library();
        if library.incognito() {
            return Err(LibraryError::Incognito);
        }
        let before = library.now().saturating_sub(age.as_secs());
        let sites = self.sites().into_iter().filter_map(|site| {
            if is_only_in_shorts(&*site) {
                // Versions up to 0.1 looked for them.
                log_problem(library.forget_new_videos(&site.info().id));
            }
            let site = site.info().id.clone();
            let pace = self.0.paces.get(&site);
            let free = pace.checked.clone().try_lock_owned().ok();
            let mut wanted = lock(&pace.before);
            *wanted = if free.is_some() { before } else { before.max(*wanted) };
            let state = (self.clone(), site, free?, false);
            Some(Box::pin(unfold(state, |(core, site, mut last, stopped)| async move {
                if stopped {
                    return None;
                }
                let checked = core.check_next(&site, &mut last).await?;
                let goes_on = match checked.what {
                    Look::Creator(_) => is_about_one_creator,
                    Look::NewVideos | Look::WatchHistory | Look::AiVideos => is_about_one_list,
                };
                let stop = checked.result.as_ref().is_err_and(|error| !goes_on(error));
                Some((checked, (core, site, last, stop)))
            })))
        });
        Ok(Box::pin(select_all(sites)))
    }

    /// Checks the creator whose turn it is, or returns `None` if there is nothing to do.
    async fn check_next(
        &self,
        site: &str,
        last: &mut OwnedMutexGuard<Option<Instant>>,
    ) -> Option<Checked> {
        let (library, pace) = (self.library(), self.0.paces.get(site));
        loop {
            // Without waiting, if there is nothing to do.
            let pause = match self.next_check(site)? {
                Next::Creator(_) if self.has_feed(site) => LONG_PAUSE,
                _ => PAUSE,
            };
            loop {
                let opened = lock(&pace.opened).map(|time| time + QUIET);
                let start = opened.max(last.map(|time| time + pause));
                match start.filter(|start| *start > Instant::now()) {
                    Some(start) => sleep_until(start).await,
                    None => break,
                }
            }
            // Much can have changed in the meantime.
            let creator = match self.next_check(site)? {
                Next::Creator(creator) => creator,
                Next::Feed => {
                    let result = self.read_feed(site).await;
                    **last = Some(Instant::now());
                    if result.as_ref().is_err_and(|e| is_about_one_list(e) || is_refusal(e)) {
                        log_problem(library.feed_failed(site));
                    }
                    let result = result.transpose()?;
                    return Some(Checked { site: site.into(), what: Look::NewVideos, result });
                }
                Next::History => {
                    let result = self.read_history(site).await;
                    **last = Some(Instant::now());
                    if result.as_ref().is_err_and(is_about_one_list) {
                        log_problem(library.watched_there_failed(site));
                    }
                    let result = result.transpose()?;
                    return Some(Checked { site: site.into(), what: Look::WatchHistory, result });
                }
                Next::Ai => {
                    let result = self.read_ai_list(site).await;
                    **last = Some(Instant::now());
                    if result.as_ref().is_err_and(is_about_one_list) {
                        log_problem(library.tried_ai_list(site, false));
                    }
                    return Some(Checked { site: site.into(), what: Look::AiVideos, result });
                }
            };
            let id = creator.item.id.clone();
            let pending = self.pending_check(site, &id);
            let page =
                self.ask(site, |site| async move { site.creator_videos(id, None).await }).await;
            let result = match page {
                Ok(page) => {
                    **last = Some(Instant::now());
                    log_problem(library.accepted(site));
                    log_problem(library.found_ai(site, &page.items).map(drop));
                    match library.checked(&creator, &page.items) {
                        Ok(new) => {
                            // Otherwise their page could be older than this check.
                            self.keep(pending, &page);
                            Ok(new)
                        }
                        Err(error) => {
                            log::warn!("could not save a check: {error}");
                            return None;
                        }
                    }
                }
                // Then the plugin didn't ask the site.
                Err(CallError::Site(Error::Unsupported)) => {
                    log::debug!("{site}: has no list of videos for this kind of creator");
                    if let Err(error) = library.tried(&creator) {
                        log::warn!("could not save a check: {error}");
                        return None;
                    }
                    continue;
                }
                Err(error) => {
                    **last = Some(Instant::now());
                    if is_about_one_creator(&error) {
                        log_problem(library.tried(&creator));
                    }
                    Err(error)
                }
            };
            return Some(Checked { site: site.into(), what: Look::Creator(creator), result });
        }
    }

    /// Reads a site's list of new videos, as far as it is new. Returns `None` if it can't be saved.
    async fn read_feed(&self, site: &str) -> Result<Option<u32>, CallError> {
        let (library, mut videos, mut cursor) = (self.library(), Vec::new(), None);
        for number in 0..FEED_PAGES {
            if number > 0 {
                tokio::time::sleep(PAUSE).await;
            }
            let page = self.ask(site, |site| async move { site.new_videos(cursor).await }).await?;
            videos.extend(page.items);
            cursor = page.next;
            if cursor.is_none() || library.feed_is_complete(site, &videos).unwrap_or(true) {
                break;
            }
        }
        log_problem(library.found_ai(site, &videos).map(drop));
        // This doesn't end a break, because the site can still refuse the pages of creators.
        let new = library.feed_read(site, &videos);
        if new.as_ref().is_ok_and(|new| *new > 0) {
            // The pages that were kept don't have the new ones.
            for creator in videos.iter().filter_map(|video| video.creator.as_ref()) {
                let question = Question::CreatorVideos(creator.id.clone());
                log_problem(library.ask_again(Some(site), &question));
            }
        }
        Ok(new.inspect_err(|error| log::warn!("could not save a check: {error}")).ok())
    }

    /// Reads what someone watched on the site, up to what is known. Returns `None` if it can't be
    /// saved. Nothing is saved before the end, because the next time would stop at it.
    async fn read_history(&self, site: &str) -> Result<Option<u32>, CallError> {
        let (library, mut videos, mut cursor) = (self.library(), Vec::new(), None);
        for number in 0..HISTORY_PAGES {
            if number > 0 {
                tokio::time::sleep(PAUSE).await;
            }
            let page =
                self.ask(site, |site| async move { site.watch_history(cursor).await }).await?;
            // Not the first one, because that can be an old one that someone watched again.
            let known = page
                .items
                .last()
                .is_none_or(|item| library.knows_watched_there(site, &item.id).unwrap_or(true));
            videos.extend(page.items);
            cursor = page.next;
            if known || cursor.is_none() {
                break;
            }
        }
        let new = library.watched_there(site, &videos);
        Ok(new.inspect_err(|error| log::warn!("could not save what was watched: {error}")).ok())
    }

    /// Reads the newest videos that the site says were made with AI, up to what is known. Each page
    /// is saved right away, and returns how many we didn't know.
    async fn read_ai_list(&self, site: &str) -> Result<u32, CallError> {
        let (library, mut new, mut cursor) = (self.library(), 0, None);
        let worked = library.ai_list_tried(site).is_ok_and(|tried| tried.is_some_and(|(_, ok)| ok));
        for number in 0..AI_PAGES {
            if number > 0 {
                tokio::time::sleep(PAUSE).await;
            }
            let page = self.ask(site, |site| async move { site.ai_videos(cursor).await }).await?;
            // A page can be from several lists of the site, of which only one goes on with new videos.
            let known = page.items.iter().filter(|item| library.knows_ai(site, &item.id)).count();
            let up_to_date = worked && known * 10 >= page.items.len() * 9;
            let found = library.found_ai(site, &page.items);
            new += found.inspect_err(|error| log::warn!("could not save it: {error}")).unwrap_or(0);
            cursor = page.next;
            if up_to_date || cursor.is_none() {
                break;
            }
        }
        log_problem(library.tried_ai_list(site, true));
        Ok(new)
    }

    /// Whether a site has a list of the new videos of everyone that someone follows there.
    fn has_feed(&self, site: &str) -> bool {
        self.has_own(site, Features::NEW_VIDEOS)
    }

    /// Whether a site can do something for someone who is logged in, and they are.
    fn has_own(&self, site: &str, feature: Features) -> bool {
        let has = |site: Arc<dyn Site>| site.info().features.contains(feature);
        self.site(site).is_some_and(has) && self.is_logged_in(site)
    }

    fn next_check(&self, site: &str) -> Option<Next> {
        let library = self.library();
        let before = *lock(&self.0.paces.get(site).before);
        let off = library.incognito() || library.settings().sites_off.iter().any(|off| off == site);
        // Its plugin can be gone since the check began.
        if off || self.site(site).is_none() {
            return None;
        }
        let next = || {
            if self.has_own(site, Features::WATCH_HISTORY)
                && !self.has_break(site)
                && library.watched_there_tried(site)?.is_none_or(|tried| tried <= before)
            {
                return Ok(Some(Next::History));
            }
            let has_list = |site: Arc<dyn Site>| site.info().features.contains(Features::AI_VIDEOS);
            if library.settings().hide_ai
                && self.site(site).is_some_and(has_list)
                && !self.has_break(site)
                && library.ai_list_tried(site)?.is_none_or(|(tried, _)| {
                    tried <= library.now().saturating_sub(AI_AGAIN.as_secs())
                })
            {
                return Ok(Some(Next::Ai));
            }
            if self.site(site).is_some_and(|site| is_only_in_shorts(&*site)) {
                return Ok(None);
            }
            // Nobody to look for.
            let Some(_) = library.unchecked(site, Timestamp::MAX, Timestamp::MAX)? else {
                return Ok(None);
            };
            let mut before_in_feed = before;
            if self.has_feed(site) {
                let (tried, worked) = library.feed_tried(site)?.unzip();
                // PornHub refused the pages of creators while others still worked. So a break only
                // holds for the list if that was refused too.
                let free = worked != Some(false) || !self.has_break(site);
                if free && tried.is_none_or(|tried| tried <= before) {
                    return Ok(Some(Next::Feed));
                }
                if worked == Some(true) {
                    before_in_feed = before.min(library.now().saturating_sub(RARELY.as_secs()));
                }
            }
            if self.has_break(site) {
                return Ok(None);
            }
            Ok(library.unchecked(site, before, before_in_feed)?.map(Next::Creator))
        };
        next().unwrap_or_else(|error: LibraryError| {
            log::warn!("could not read the subscriptions: {error}");
            None
        })
    }

    /// Whether to ask a site for nothing that someone didn't ask for.
    pub(crate) fn has_break(&self, site: &str) -> bool {
        self.library().break_until(site).is_ok_and(|until| until.is_some())
    }

    /// Remembers that someone opened something, so that checks wait.
    pub(crate) fn opened(&self, site: &str) {
        *lock(&self.0.paces.get(site).opened) = Some(Instant::now());
    }

    /// Notices when a site refuses something.
    pub(crate) fn note<T>(&self, site: &str, result: &Result<T, CallError>) {
        if result.as_ref().is_err_and(is_refusal) {
            log_problem(self.library().refused(site));
        }
    }
}
