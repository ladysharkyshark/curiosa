//! Logins. Someone logs in with their browser, and the app copies the cookies.

use std::sync::Arc;

use crate::core::log_problem;
use crate::hosts::Hosts;
use crate::library::Login;
use crate::types::{Account, CreatorPage, Error};
use crate::{
    Answer, CallError, Cookie, Cookies, Core, Engine, Library, LibraryError, Site, SiteCreator,
};

/// How many pages of subscriptions to copy, in case that a site never stops.
const MAX_PAGES: usize = 200;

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
        let (library, site) = (self.library().clone(), self.site(site).cloned());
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

    /// Follows everyone in the library that someone follows on a site, and returns how many are new.
    /// This can take a while.
    pub fn copy_subscriptions(&self, site: &str) -> Answer<'static, u32, LoginError> {
        let (core, site) = (self.clone(), site.to_owned());
        Box::pin(async move {
            let (mut new, mut cursor) = (0, None);
            for _ in 0..MAX_PAGES {
                let page = core.site_subscriptions(&site, cursor.clone()).await?;
                let creators = page.items.into_iter();
                let creators: Vec<_> =
                    creators.map(|item| SiteCreator { site: site.clone(), item }).collect();
                new += core.library().subscribe_all(&creators)?;
                if page.next.is_none() || page.next == cursor {
                    break;
                }
                cursor = page.next;
            }
            Ok(new)
        })
    }

    /// The site with someone's login, unless there is none or the library is incognito.
    pub(crate) fn login(&self, site: &str) -> Option<LoggedIn> {
        let (login, engine) = self.library().login(site).unwrap_or_else(|error| {
            log::warn!("could not read the login: {error}");
            None
        })?;
        let cookies = Cookies::of(&login, engine);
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
            (_, Some(login)) => login.call(call),
        }
    }
}
