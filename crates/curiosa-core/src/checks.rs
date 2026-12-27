//! Looking for new videos of subscriptions, slowly enough that the sites don't mind.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::stream::{Stream, select_all, unfold};
use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, sleep_until};

use crate::core::log_problem;
use crate::types::{Block, Error, RequestError, Timestamp};
use crate::{CallError, Core, LibraryError, SiteCreator};

/// Between two creators of the same site. PornHub refused everything after some dozens of them at
/// once.
const PAUSE: Duration = Duration::from_secs(10);
/// How long a site is left alone after someone opened something on it.
const QUIET: Duration = Duration::from_secs(5);

/// What [`Core::check_subscriptions`] found for one creator.
#[derive(Debug)]
pub struct Checked {
    /// Who.
    pub creator: SiteCreator,
    /// How many of their videos are new.
    pub result: Result<u32, CallError>,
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

impl Core {
    /// Looks for new videos of the creators that were not checked for this long, and returns what it
    /// finds one by one. It is saved right away.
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
                let stop = checked.result.as_ref().is_err_and(|error| !is_about_one_creator(error));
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
            self.next_creator(site)?;
            loop {
                let opened = lock(&pace.opened).map(|time| time + QUIET);
                let start = opened.max(last.map(|time| time + PAUSE));
                match start.filter(|start| *start > Instant::now()) {
                    Some(start) => sleep_until(start).await,
                    None => break,
                }
            }
            // Much can have changed in the meantime.
            let creator = self.next_creator(site)?;
            let id = creator.item.id.clone();
            let page =
                self.ask(site, |site| async move { site.creator_videos(id, None).await }).await;
            let result = match page {
                Ok(page) => {
                    **last = Some(Instant::now());
                    log_problem(library.accepted(site));
                    match library.checked(&creator, &page.items) {
                        Ok(new) => Ok(new),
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
            return Some(Checked { creator, result });
        }
    }

    fn next_creator(&self, site: &str) -> Option<SiteCreator> {
        let library = self.library();
        let before = *lock(&self.0.paces.get(site).before);
        let off = library.incognito() || library.settings().sites_off.iter().any(|off| off == site);
        // Its plugin can be gone since the check began.
        if off || self.has_break(site) || self.site(site).is_none() {
            return None;
        }
        library.unchecked(site, before).unwrap_or_else(|error| {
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
