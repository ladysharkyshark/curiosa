//! Logins. Someone logs in with their browser, and the app copies the cookies.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use crate::core::log_problem;
use crate::hosts::Hosts;
use crate::http::Token;
use crate::library::{Login, Secret};
use crate::types::{Account, CreatorPage, Error, Features, VideoPage};
use crate::{
    Answer, CHROME_USER_AGENT, CallError, Cookie, Cookies, Core, Engine, Library, LibraryError,
    Site, SiteCreator, SiteNiche, USER_AGENT,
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
    /// How many niches are new.
    pub new_niches: u32,
    /// The lists that the plugin can't read, in the plural, such as `channels`.
    pub missing: Vec<String>,
    /// Why it ended before all pages were there, if it did.
    pub stopped: Option<CallError>,
}

/// Why a login does not work.
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    /// The cookies or the token are not from someone who is logged in.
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
            let hosts = Hosts::of(&*site);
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
            library.log_in(&login, &Secret::Cookies(cookies, engine))?;
            Ok(login.account)
        })
    }

    /// Logs in to a site with a token that someone made on its [page](crate::types::Info::token_page) for
    /// that, once the site has confirmed it. Only the site itself gets it, and not its plugin.
    pub fn log_in_with_token(
        &self,
        site: &str,
        token: &str,
    ) -> Answer<'static, Account, LoginError> {
        let (core, id, secret) = (self.clone(), site.to_owned(), token.trim().to_owned());
        Box::pin(async move {
            let site = core.site(&id).ok_or(CallError::NoPlugin)?;
            if core.library().incognito() {
                return Err(LibraryError::Incognito.into());
            }
            if core.needs_server(&id) {
                return Err(CallError::NoServer.into());
            }
            let server = site.address().filter(|_| site.info().token_page.is_some());
            let server = server.ok_or(Error::Unsupported)?;
            // Anything else can't be in a header.
            if secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err(LoginError::NotLoggedIn);
            }
            let token = Token { secret, server };
            let jar = Cookies::of_token(token.clone());
            let account = site.logged_in(jar).ok_or(Error::Unsupported)?.account().await;
            let account = account.map_err(|error| match error {
                CallError::Site(Error::LoginRequired) => LoginError::NotLoggedIn,
                error => error.into(),
            })?;
            // Someone can have entered another server in the meantime.
            let now = core.site(&id).ok_or(CallError::NoPlugin)?.address();
            if now.as_ref() != Some(&token.server) {
                return Err(CallError::LoggedOut.into());
            }
            core.library()
                .log_in(&Login { site: id, account: account.clone() }, &Secret::Token(token))?;
            Ok(account)
        })
    }

    /// The addresses whose cookies [`log_in`](Self::log_in) needs, the site itself first.
    pub fn login_addresses(&self, site: &str) -> Vec<String> {
        self.site(site).map(|site| addresses(&*site)).unwrap_or_default()
    }

    /// The name of the browser that the core looks like at a site, for players that load the videos of a
    /// page that the core has read.
    pub fn user_agent(&self, site: &str) -> &'static str {
        match self.login(site).map(|login| login.cookies.engine()) {
            Some(Engine::Chromium) => CHROME_USER_AGENT,
            _ => USER_AGENT,
        }
    }

    /// Where someone makes a token for [`log_in_with_token`](Self::log_in_with_token), if the site has
    /// that. Then its cookies are not of use.
    pub fn token_page(&self, site: &str) -> Option<String> {
        let site = self.site(site)?;
        Some(site.address()? + site.info().token_page.as_ref()?)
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
            let addresses = addresses(&*site);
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

    /// The videos that someone watched on the site, the last one first.
    pub fn watch_history(&self, site: &str, cursor: Option<String>) -> Answer<'static, VideoPage> {
        self.call_logged_in(site, |site| async move { site.watch_history(cursor).await })
    }

    /// Follows every creator and niche in the library that someone follows on a site. This can take a while, and only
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
            if copied.stopped.is_none() {
                core.copy_niches(&site, &mut copied).await?;
            }
            Ok(copied)
        })
    }

    async fn copy_niches(&self, site: &str, copied: &mut Copied) -> Result<(), LibraryError> {
        let has = |site: Arc<dyn Site>| site.info().features.contains(Features::NICHES);
        if !self.site(site).is_some_and(has) {
            return Ok(());
        }
        let mut cursor = None;
        for _ in 0..MAX_PAGES {
            tokio::time::sleep(PAUSE).await;
            let asked = cursor.clone();
            let ask = |site: Arc<dyn Site>| async move { site.followed_niches(asked).await };
            let page = match self.call_logged_in(site, ask).await {
                Ok(page) => page,
                // Its niches can be there without a list of the ones that someone follows.
                Err(CallError::Site(Error::Unsupported)) => break,
                Err(error) => {
                    copied.stopped = Some(error);
                    break;
                }
            };
            let niches = page.items.into_iter().map(|item| SiteNiche { site: site.into(), item });
            copied.new_niches += self.library().follow_from_account(&niches.collect::<Vec<_>>())?;
            if page.next.is_none() || page.next == cursor {
                break;
            }
            cursor = page.next;
        }
        Ok(())
    }

    /// The site with someone's login, unless there is none or the library is incognito.
    pub(crate) fn login(&self, site: &str) -> Option<LoggedIn> {
        let secret = self.library().login(site).unwrap_or_else(|error| {
            log::warn!("could not read the login: {error}");
            None
        });
        let mut kept = self.0.cookies.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(secret) = secret else {
            // After logging out, nothing of the login stays in memory either.
            kept.remove(site);
            return None;
        };
        let (login, cookies) = match secret {
            Secret::Cookies(login, engine) => {
                let cookies = kept.entry(site.into()).or_default();
                if !cookies.go_on_with(&login, engine) {
                    *cookies = Cookies::of(&login, engine);
                }
                (login, cookies.clone())
            }
            Secret::Token(token) => (vec![], Cookies::of_token(token)),
        };
        drop(kept);
        let site = self.site(site)?.logged_in(cookies.clone())?;
        Some(LoggedIn { site, login, cookies, library: self.library().clone() })
    }

    /// The site for downloading pictures and streams: with the login if they need it.
    pub(crate) fn media_site(&self, site: &str) -> Option<Arc<dyn Site>> {
        let plain = self.site(site)?;
        let needed = plain.info().features.contains(Features::MEDIA_LOGIN);
        let login = if needed { self.login(site) } else { None };
        Some(login.map_or(plain, |login| login.site))
    }

    /// The `Authorization` header that a player has to send for a stream or a preview, for sites where
    /// people log in with a token. Don't log it, and don't let it follow a redirect to another server.
    pub fn media_authorization(&self, site: &str, url: &str) -> Option<String> {
        let needed = self.site(site)?.info().features.contains(Features::MEDIA_LOGIN);
        let url = url::Url::parse(url).ok().filter(|_| needed)?;
        self.login(site)?.cookies.authorization(&url)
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

/// Where a browser is asked for cookies.
fn addresses(site: &dyn Site) -> Vec<String> {
    let mut addresses = Hosts::of(site).addresses();
    addresses.extend(site.info().login_addresses.iter().cloned());
    addresses
}
