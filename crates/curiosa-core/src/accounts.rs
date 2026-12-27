//! Logins. Someone logs in with their browser, and the app copies the cookies.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use crate::core::log_problem;
use crate::hosts::Hosts;
use crate::library::Login;
use crate::types::{Account, CreatorPage, Error, VideoPage};
use crate::{
    Answer, CallError, Cookie, Cookies, Core, Engine, Library, LibraryError, Site, SiteCreator,
};

/// How many pages of subscriptions to copy, in case that a site never stops.
const MAX_PAGES: usize = 200;
/// Between two of them. Someone waits for this, but a site can refuse too many at once.
const PAUSE: Duration = Duration::from_secs(2);

/// What [`Core::copy_subscriptions`] did.
#[derive(Debug, Default)]
pub struct Copied {
    /// How many creators are new.
    pub new: u32,
    /// The lists that the plugin can't read, in the plural, such as `channels`.
    pub missing: Vec<String>,
    /// Why it ended before all pages were there, if it did.
    pub stopped: Option<CallError>,
}

/// Why a login does not work.
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    /// The cookies are not from someone who is logged in.
    #[error("nobody is logged in to this site there")]
    NotLoggedIn,
    /// The browser's cookies could not be read.
    #[error("could not read the browser's cookies: {0}")]
    Browser(String),
    /// The site could not be asked.
    #[error(transparent)]
    Site(#[from] CallError),
    /// It could not be saved, for example because the library is incognito.
    #[error(transparent)]
    Library(#[from] LibraryError),
}

impl From<Error> for LoginError {
    fn from(error: Error) -> Self {
        Self::Site(error.into())
    }
}

/// A site with someone's login, for one call.
pub(crate) struct LoggedIn {
    site: Arc<dyn Site>,
    /// What the login was before the call.
    login: Vec<Cookie>,
    cookies: Cookies,
    library: Library,
}

impl LoggedIn {
    /// Calls the site, and saves what it changed in the login. Many sites replace cookies now and
    /// then, and stop accepting the old ones.
    pub(crate) fn call<T, F>(self, call: impl FnOnce(Arc<dyn Site>) -> F) -> Answer<'static, T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallError>> + Send + 'static,
    {
        let Self { site, login, cookies, library } = self;
        let id = site.info().id.clone();
        let answer = call(site);
        Box::pin(async move {
            let result = answer.await;
            let changes = cookies.changes(&login);
            if !changes.is_empty() {
                log_problem(library.renew_login(&id, &changes));
            }
            match result {
                Err(CallError::Site(Error::LoginRequired)) => Err(CallError::LoginExpired),
                result => result,
            }
        })
    }
}

impl Core {
    /// Logs in to a site with the cookies of a browser, once the site has confirmed them. From then
    /// on, every call for this site uses the account, except while the library is incognito.
    ///
    /// `engine` is the kind of browser that they are from. Cookies for other sites are left out.
    pub fn log_in(
        &self,
        site: &str,
        mut cookies: Vec<Cookie>,
        engine: Engine,
    ) -> Answer<'static, Account, LoginError> {
        let (core, library, site) = (self.clone(), self.library().clone(), self.site(site));
        Box::pin(async move {
            let site = site.ok_or(CallError::NoPlugin)?;
            if library.incognito() {
                return Err(LibraryError::Incognito.into());
            }
            let hosts = Hosts::new(&site.info().site_hosts).unwrap_or_default();
            cookies.retain(|cookie| hosts.get_cookies_of(&cookie.domain, cookie.host_only));
            if cookies.is_empty() {
                return Err(LoginError::NotLoggedIn);
            }
            let jar = Cookies::of(&cookies, engine);
            let account = site.logged_in(jar.clone()).ok_or(Error::Unsupported)?.account().await;
            let account = account.map_err(|error| match error {
                CallError::Site(Error::LoginRequired) => LoginError::NotLoggedIn,
                error => error.into(),
            })?;
            for (old, new) in jar.changes(&cookies) {
                cookies.iter_mut().filter(|cookie| **cookie == old).for_each(|c| *c = new.clone());
            }
            let login = Login { site: site.info().id.clone(), account };
            // The next plugin with this ID can be from someone else.
            core.site(&login.site).ok_or(CallError::NoPlugin)?;
            library.log_in(&login, &cookies, engine)?;
            Ok(login.account)
        })
    }

    /// Logs in to a site with the login of a browser on this computer. Tries all of its profiles.
    #[cfg(target_os = "linux")]
    pub fn log_in_from(
        &self,
        site: &str,
        browser: &crate::InstalledBrowser,
    ) -> Answer<'static, Account, LoginError> {
        let (core, id, browser) = (self.clone(), site.to_owned(), browser.clone());
        Box::pin(async move {
            let site = core.site(&id).ok_or(CallError::NoPlugin)?;
            let addresses = Hosts::new(&site.info().site_hosts).unwrap_or_default().addresses();
            let mut problem = LoginError::NotLoggedIn;
            for profile in browser.profiles() {
                let error = match browser.cookies(profile, &addresses).await {
                    Ok(cookies) => match core.log_in(&id, cookies, browser.engine()).await {
                        Ok(account) => return Ok(account),
                        Err(error) => error,
                    },
                    Err(error) => LoginError::Browser(error),
                };
                // That nobody is logged in to some old profile says the least.
                if matches!(problem, LoginError::NotLoggedIn) {
                    problem = error;
                }
            }
            Err(problem)
        })
    }

    /// Asks a site who is logged in, to find out whether the login still works.
    pub fn account(&self, site: &str) -> Answer<'static, Account> {
        self.call_logged_in(site, |site| async move { site.account().await })
    }

    /// Whether calls for this site use an account.
    pub fn is_logged_in(&self, site: &str) -> bool {
        self.login(site).is_some()
    }

    /// The creators that someone follows on a site, from their account.
    pub fn site_subscriptions(
        &self,
        site: &str,
        cursor: Option<String>,
    ) -> Answer<'static, CreatorPage> {
        self.call_logged_in(site, |site| async move { site.subscriptions(cursor).await })
    }

    /// The videos of all those creators together, the newest first.
    pub fn new_videos(&self, site: &str, cursor: Option<String>) -> Answer<'static, VideoPage> {
        self.call_logged_in(site, |site| async move { site.new_videos(cursor).await })
    }

    /// Follows everyone in the library that someone follows on a site. This can take a while, and only
    /// fails if nothing at all can be copied.
    pub fn copy_subscriptions(&self, site: &str) -> Answer<'static, Copied, LoginError> {
        let (core, site) = (self.clone(), site.to_owned());
        Box::pin(async move {
            let (mut copied, mut cursor) = (Copied::default(), None);
            for number in 0..MAX_PAGES {
                if number > 0 {
                    tokio::time::sleep(PAUSE).await;
                }
                let page = match core.site_subscriptions(&site, cursor.clone()).await {
                    Ok(page) => page,
                    Err(error) if number == 0 => return Err(error.into()),
                    Err(error) => {
                        copied.stopped = Some(error);
                        break;
                    }
                };
                copied.missing.extend(page.missing);
                let creators = page.items.into_iter();
                let creators: Vec<_> =
                    creators.map(|item| SiteCreator { site: site.clone(), item }).collect();
                copied.new += core.library().subscribe_from_account(&creators)?;
                if page.next.is_none() || page.next == cursor {
                    break;
                }
                cursor = page.next;
            }
            Ok(copied)
        })
    }

    /// The site with someone's login, unless there is none or the library is incognito.
    pub(crate) fn login(&self, site: &str) -> Option<LoggedIn> {
        let (login, engine) = self.library().login(site).unwrap_or_else(|error| {
            log::warn!("could not read the login: {error}");
            None
        })?;
        let cookies = {
            let mut kept = self.0.cookies.lock().unwrap_or_else(PoisonError::into_inner);
            let cookies = kept.entry(site.into()).or_default();
            if !cookies.go_on_with(&login, engine) {
                *cookies = Cookies::of(&login, engine);
            }
            cookies.clone()
        };
        let site = self.site(site)?.logged_in(cookies.clone())?;
        Some(LoggedIn { site, login, cookies, library: self.library().clone() })
    }

    /// For what only accounts have.
    pub(crate) fn call_logged_in<T, F>(
        &self,
        site: &str,
        call: impl FnOnce(Arc<dyn Site>) -> F,
    ) -> Answer<'static, T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallError>> + Send + 'static,
    {
        match (self.site(site), self.login(site)) {
            (None, _) => Box::pin(async { Err(CallError::NoPlugin) }),
            (_, None) => Box::pin(async { Err(CallError::LoggedOut) }),
            (_, Some(login)) => {
                self.opened(site);
                let (core, site, answer) = (self.clone(), site.to_owned(), login.call(call));
                Box::pin(async move {
                    let result = answer.await;
                    core.note(&site, &result);
                    result
                })
            }
        }
    }
}
