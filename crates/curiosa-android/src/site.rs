//! The page of one site: what someone can set for its plugin, and their account there.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::types::{Features, SettingKind};
use curiosa_core::{
    CHROME_USER_AGENT, Cookie, Engine, LoginError, PluginSetting, SettingValue, chrome_brands,
    l10n, words,
};
use url::Url;

use crate::core::{Core, Problem};
use crate::run::{Listener, Stop, load, log_problem};

/// What the page shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SiteView {
    /// What it is called.
    pub name: String,
    /// The settings of its plugin.
    pub settings: Vec<SettingRow>,
    /// Someone's account there.
    pub account: AccountView,
    /// The name of the setting for how many places it gets in mixed lists.
    pub videos_from: String,
    /// The name of the switch for [`SitePage::send_watched`].
    pub tell_watched: String,
    /// What the site gets to know then.
    pub tell_watched_details: String,
    /// The name of the switch for [`SitePage::send_likes`].
    pub tell_likes: String,
    /// What that does.
    pub tell_likes_details: String,
    /// The name of the switch for [`SitePage::send_subscriptions`].
    pub tell_subscriptions: String,
}

/// A setting of a plugin.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingRow {
    /// For [`SitePage::change`].
    pub id: String,
    /// What it is called.
    pub name: String,
    /// More about it. Can be empty.
    pub details: String,
    /// How to change it.
    pub control: SettingControl,
}

/// What to change a setting with, and what it is now.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SettingControl {
    /// A switch.
    Switch {
        /// Whether it is on.
        on: bool,
    },
    /// One of several.
    Choice {
        /// All of them.
        options: Vec<SettingOption>,
        /// The name of the one that is chosen.
        chosen: String,
    },
    /// Something to type.
    Field {
        /// What was entered.
        words: String,
        /// Whether it only takes digits.
        digits: bool,
        /// Whether it is the address of a server, which can be in the home network.
        server: bool,
        /// What to know before changing it.
        note: Option<String>,
    },
}

/// One of several values.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SettingOption {
    /// For [`SettingEntry::Choice`].
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// What someone entered for a setting.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum SettingEntry {
    /// For a switch.
    Switch {
        /// Whether it is on.
        on: bool,
    },
    /// The ID of a choice.
    Choice {
        /// See [`SettingOption::id`].
        id: String,
    },
    /// For a field.
    Words {
        /// As typed.
        words: String,
    },
}

/// An account, or how to log in.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AccountView {
    /// Who is logged in, or what to do.
    pub words: String,
    /// Whether someone is logged in.
    pub logged_in: bool,
    /// How to log in, if that is possible now.
    pub way: Option<LoginWay>,
    /// Whether the site is being asked.
    pub busy: bool,
    /// Why it didn't work the last time.
    pub problem: Option<String>,
    /// What happens with the login.
    pub kept: Option<String>,
    /// Whether to tell the site what someone watches. Only if that is possible.
    pub sends_watched: Option<bool>,
    /// The same for what someone likes.
    pub sends_likes: Option<bool>,
    /// The same for whom someone follows.
    pub sends_subscriptions: Option<bool>,
    /// Whether [`SitePage::copy_subscriptions`] is possible.
    pub can_copy: bool,
    /// What came of it.
    pub copied: Option<String>,
}

/// How someone logs in.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LoginWay {
    /// On the site's own pages, in a web view. Then [`SitePage::log_in`].
    Web {
        /// Where to start.
        address: String,
        /// Whose cookies are needed.
        cookies_of: Vec<String>,
    },
    /// With a token, for [`SitePage::log_in_with_token`].
    Token {
        /// Where someone makes one.
        address: String,
    },
}

/// The page of a site.
#[derive(uniffi::Object)]
pub struct SitePage(Arc<Inner>);

struct Inner {
    core: curiosa_core::Core,
    listener: Arc<dyn Listener>,
    site: String,
    login: Mutex<Login>,
}

#[derive(Default)]
struct Login {
    asking: Option<Stop>,
    problem: Option<String>,
    copied: Option<String>,
}

/// The browser that the web view has to look like, because the core uses its login as this one.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Browser {
    /// Its name in every request.
    pub user_agent: String,
    /// Its brands, and their versions.
    pub brands: Vec<Brand>,
}

/// A name of a browser.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Brand {
    /// Such as `Chromium`.
    pub name: String,
    /// Such as `159`.
    pub version: String,
}

/// For the settings of the web view.
#[uniffi::export]
pub fn browser() -> Browser {
    let brands = chrome_brands().into_iter();
    let brands =
        brands.map(|(name, version)| Brand { name: name.into(), version: version.to_string() });
    Browser { user_agent: CHROME_USER_AGENT.into(), brands: brands.collect() }
}

#[uniffi::export]
impl Core {
    /// Opens the page of a site.
    pub fn site_page(&self, site: String, listener: Arc<dyn Listener>) -> Arc<SitePage> {
        let core = self.core.clone();
        Arc::new(SitePage(Arc::new(Inner { core, listener, site, login: Mutex::default() })))
    }
}

#[uniffi::export]
impl SitePage {
    /// The page as it is now.
    pub fn read(&self) -> SiteView {
        let Inner { core, site, .. } = &*self.0;
        let features = core.site(site).map_or(Features::empty(), |site| site.info().features);
        SiteView {
            name: core.site_name(site),
            settings: core.plugin_settings(site).into_iter().map(|s| self.0.row(s)).collect(),
            account: self.0.account(),
            videos_from: l10n().videos_from(core.site_name(site)),
            tell_watched: l10n().tell_watched(core.site_name(site)),
            tell_watched_details: if features.contains(Features::REPORT_WATCHED) {
                l10n().tell_watched_details()
            } else {
                l10n().tell_views_details()
            },
            tell_likes: l10n().send_likes(core.site_name(site)),
            tell_likes_details: l10n().send_likes_details(core.site_name(site)),
            tell_subscriptions: l10n().send_subscriptions(core.site_name(site)),
        }
    }

    /// Changes a setting. The lists have to be read again then.
    pub fn change(&self, id: String, entry: SettingEntry) -> Result<(), Problem> {
        let Inner { core, site, listener, .. } = &*self.0;
        let value = match entry {
            SettingEntry::Switch { on } => Some(SettingValue::Toggle(on)),
            SettingEntry::Choice { id } => Some(SettingValue::Choice(id)),
            SettingEntry::Words { words } => {
                let settings = core.plugin_settings(site);
                let Some(setting) = settings.into_iter().find(|setting| setting.setting.id == id)
                else {
                    return Ok(());
                };
                SettingValue::typed(&setting.setting.kind, &words)?
            }
        };
        core.change_plugin_setting(site, &id, value)?;
        self.0.login().problem = None;
        listener.changed();
        Ok(())
    }

    /// Whether the site gets to know what someone watches.
    pub fn send_watched(&self, on: bool) -> Result<(), Problem> {
        let site = &self.0.site;
        self.0.core.library().change_settings(|settings| {
            settings.send_watched.retain(|other| other != site);
            if on {
                settings.send_watched.push(site.clone());
            }
        })?;
        self.0.listener.changed();
        Ok(())
    }

    /// Whether the site gets to know what someone likes.
    pub fn send_likes(&self, on: bool) -> Result<(), Problem> {
        let site = &self.0.site;
        self.0.core.library().change_settings(|settings| {
            settings.send_likes.retain(|other| other != site);
            if on {
                settings.send_likes.push(site.clone());
            }
        })?;
        self.0.listener.changed();
        Ok(())
    }

    /// Whether the site gets to know whom someone follows.
    pub fn send_subscriptions(&self, on: bool) -> Result<(), Problem> {
        let site = &self.0.site;
        self.0.core.library().change_settings(|settings| {
            settings.send_subscriptions.retain(|other| other != site);
            if on {
                settings.send_subscriptions.push(site.clone());
            }
        })?;
        self.0.listener.changed();
        Ok(())
    }

    /// Follows everyone here that someone follows on the site.
    pub fn copy_subscriptions(&self) {
        let answer = self.0.core.copy_subscriptions(&self.0.site);
        self.0.ask(
            answer,
            |name| l10n().logged_out(name),
            |name, copied| Some(words::copied(name, &copied)),
        );
    }

    /// Logs in with the cookies of the web view, once the site has confirmed them. They are as
    /// `CookieManagerCompat.getCookieInfo` returns them, for each address.
    pub fn log_in(&self, cookies: Vec<SiteCookies>) {
        let mut all: Vec<Cookie> = vec![];
        for SiteCookies { address, headers } in cookies {
            let Some(host) =
                Url::parse(&address).ok().and_then(|url| Some(url.host_str()?.to_owned()))
            else {
                continue;
            };
            for cookie in headers.iter().filter_map(|header| Cookie::from_header(header, &host)) {
                // Several addresses can have the same one.
                if !all.contains(&cookie) {
                    all.push(cookie);
                }
            }
        }
        let names: Vec<_> = all.iter().map(|cookie| cookie.name.as_str()).collect();
        log::info!("{}: a login with the cookies {}", self.0.site, names.join(" "));
        let answer = self.0.core.log_in(&self.0.site, all, Engine::Chromium);
        self.0.ask(answer, |name| l10n().nobody_logged_in_there(name), |_, _| None);
    }

    /// Logs in with a token, once the site has confirmed it.
    pub fn log_in_with_token(&self, token: String) {
        let answer = self.0.core.log_in_with_token(&self.0.site, &token);
        self.0.ask(answer, |name| l10n().token_refused(name), |_, _| None);
    }

    /// Deletes the login.
    pub fn log_out(&self) -> Result<(), Problem> {
        self.0.core.library().log_out(&self.0.site)?;
        self.0.login().problem = None;
        self.0.listener.changed();
        Ok(())
    }
}

/// The cookies that a web view has for an address. Don't log them.
#[derive(Clone, uniffi::Record)]
pub struct SiteCookies {
    /// Where they are sent.
    pub address: String,
    /// Each like a `Set-Cookie` header.
    pub headers: Vec<String>,
}

impl Inner {
    fn login(&self) -> MutexGuard<'_, Login> {
        self.login.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for an answer of the site. `nobody` says that nobody is logged in there, and `done` what came of it.
    fn ask<T: Send + 'static>(
        self: &Arc<Self>,
        answer: impl Future<Output = Result<T, LoginError>> + Send + 'static,
        nobody: fn(&str) -> String,
        done: fn(&str, T) -> Option<String>,
    ) {
        let page = Arc::downgrade(self);
        let mut login = self.login();
        (login.problem, login.copied) = (None, None);
        login.asking = Some(load(answer, move |result| {
            let Some(page) = page.upgrade() else { return };
            let name = page.core.site_name(&page.site);
            let (problem, copied) = match result {
                Ok(answer) => (None, done(&name, answer)),
                Err(LoginError::NotLoggedIn) => (Some(nobody(&name)), None),
                Err(LoginError::Site(error)) => (Some(words::error(&name, &error)), None),
                Err(error) => (Some(l10n().not_saved(error.to_string())), None),
            };
            let result = if problem.is_some() { "failed" } else { "worked" };
            log::info!("{}: asking about the account {result}", page.site);
            *page.login() = Login { asking: None, problem, copied };
            page.listener.changed();
        }));
        drop(login);
        self.listener.changed();
    }

    fn row(&self, PluginSetting { setting, value }: PluginSetting) -> SettingRow {
        let field =
            |words, digits| SettingControl::Field { words, digits, server: false, note: None };
        let control = match (setting.kind, value) {
            (SettingKind::Server, value) => {
                let words = match value {
                    Some(SettingValue::Server(address)) => address,
                    _ => String::new(),
                };
                let out = self.core.is_logged_in(&self.site);
                let note = out.then(|| l10n().save_logs_out());
                SettingControl::Field { words, digits: false, server: true, note }
            }
            (SettingKind::Choice(choice), Some(SettingValue::Choice(id))) => {
                let options = choice.options;
                let chosen = options.iter().find(|option| option.id == id);
                let chosen = chosen.map(|option| option.name.clone()).unwrap_or_default();
                let options = options.into_iter();
                let options =
                    options.map(|option| SettingOption { id: option.id, name: option.name });
                SettingControl::Choice { options: options.collect(), chosen }
            }
            (_, Some(SettingValue::Toggle(on))) => SettingControl::Switch { on },
            (_, Some(SettingValue::Number(number))) => field(number.to_string(), true),
            (_, Some(SettingValue::Text(words))) => field(words, false),
            _ => field(String::new(), false),
        };
        SettingRow { id: setting.id, name: setting.name, details: setting.description, control }
    }

    fn account(&self) -> AccountView {
        let (core, id) = (&self.core, &self.site);
        let info =
            core.site(id).map(|site| (site.info().features, site.info().token_page.is_some()));
        let (features, with_token) = info.unwrap_or((Features::empty(), false));
        let name = core.site_name(id);
        let logins = log_problem(core.library().logins()).unwrap_or_default();
        let account = logins.into_iter().find(|login| login.site == *id).map(|login| login.account);
        let logged_in = account.is_some();
        let (words, way) = if let Some(account) = account {
            let words = match account.name.as_str() {
                "" => l10n().logged_in(account.premium),
                who => l10n().logged_in_as(account.premium, who),
            };
            (words, None)
        } else if !features.contains(Features::ACCOUNT) {
            (l10n().login_impossible(), None)
        } else if core.needs_server(id) {
            (l10n().login_needs_server(), None)
        } else if core.library().incognito() {
            (l10n().login_not_incognito(), None)
        } else if let Some(address) = core.token_page(id) {
            (l10n().make_token_where(name.as_str()), Some(LoginWay::Token { address }))
        } else {
            let address = core.site(id).and_then(|site| site.address()).unwrap_or_default();
            let way = LoginWay::Web { address, cookies_of: core.login_addresses(id) };
            (l10n().login_on_page(name.as_str()), Some(way))
        };
        let kept = features.contains(Features::ACCOUNT).then(|| {
            let needed = if features.contains(Features::NEEDS_ACCOUNT) {
                l10n().account_needed()
            } else {
                l10n().account_optional()
            };
            let kept = if with_token {
                l10n().token_kept_on_phone()
            } else {
                l10n().login_kept_on_phone()
            };
            format!("{needed} {kept}")
        });
        let settings = core.library().settings();
        let sends = |feature, sites: &[String]| {
            let can = logged_in && features.intersects(feature);
            can.then(|| sites.iter().any(|on| on == id))
        };
        let login = self.login();
        AccountView {
            words: if login.asking.is_some() { l10n().asking_site(name.as_str()) } else { words },
            logged_in,
            way,
            busy: login.asking.is_some(),
            problem: login.problem.clone(),
            kept,
            sends_watched: sends(
                Features::REPORT_WATCHED | Features::REPORT_VIEW,
                &settings.send_watched,
            ),
            sends_likes: sends(Features::SET_LIKED, &settings.send_likes),
            sends_subscriptions: sends(Features::SET_SUBSCRIBED, &settings.send_subscriptions),
            can_copy: logged_in
                && features.contains(Features::SUBSCRIPTIONS)
                && !core.library().incognito(),
            copied: login.copied.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::ListKind;
    use crate::made_up::{self, Changes};

    fn page(core: &Core, site: &str, changes: &Changes) -> Arc<SitePage> {
        core.site_page(site.into(), changes.listener())
    }

    fn wait(page: &SitePage, changes: &Changes) -> AccountView {
        changes.wait(|| Some(page.read().account).filter(|account| !account.busy))
    }

    fn cookies(value: &str) -> Vec<SiteCookies> {
        let headers = vec![format!("made-up-login={value}; path=/; secure"), "other=1".into()];
        let address =
            |address: &str| SiteCookies { address: address.into(), headers: headers.clone() };
        // Also from where someone went in between, which must not matter.
        vec![address("https://alpha.test/"), address("https://elsewhere.test/")]
    }

    #[test]
    fn logs_in_with_the_cookies_of_the_web_view() {
        let (core, changes) = (made_up::core(), Changes::default());
        let page = page(&core, "alpha", &changes);
        let before = page.read().account;
        let way = LoginWay::Web {
            address: "https://alpha.test".into(),
            cookies_of: vec!["https://alpha.test/".into()],
        };
        assert_eq!((before.way, before.logged_in), (Some(way), false));

        page.log_in(cookies("no"));
        let refused = wait(&page, &changes);
        assert!(refused.problem.unwrap().starts_with("Nobody is logged in to Alpha there."));
        assert!(!refused.logged_in);

        page.log_in(cookies("yes"));
        let account = wait(&page, &changes);
        assert_eq!((account.problem, account.logged_in, account.way), (None, true, None));
        assert_eq!(account.words, "Logged in as ann");
        assert_eq!(account.sends_watched, Some(false));
        page.send_watched(true).unwrap();
        assert_eq!(page.read().account.sends_watched, Some(true));
        assert_eq!(account.sends_likes, Some(false));
        page.send_likes(true).unwrap();
        assert!(core.core.sends_likes("alpha"));
        page.send_subscriptions(true).unwrap();
        assert!(core.core.sends_subscriptions("alpha"));

        assert!(account.can_copy);
        page.copy_subscriptions();
        let copied = wait(&page, &changes);
        assert_eq!(copied.copied.as_deref(), Some("You follow 3 more creators here now."));
        assert_eq!(core.core.library().subscriptions().unwrap().len(), 3);

        // The web view had this browser's name, so everything else needs it too.
        assert_eq!(core.core.user_agent("alpha"), browser().user_agent);

        page.log_out().unwrap();
        assert!(!page.read().account.logged_in);
    }

    #[test]
    fn a_server_and_a_token_make_a_site_work() {
        let (core, changes) = (made_up::core(), Changes::default());
        let lists = Changes::default();
        let list = core.list(ListKind::Popular, lists.listener());
        let sites = |list: &crate::list::VideoList| {
            let rows = list.read().rows;
            rows.iter().filter(|row| row.site == "gamma").count()
        };
        assert_eq!(sites(&list), 0);

        let page = page(&core, "gamma", &changes);
        let view = page.read();
        assert_eq!(view.account.way, None);
        assert_eq!(view.account.words, "Enter the address of your server first");
        let ids: Vec<_> = view.settings.iter().map(|setting| setting.id.as_str()).collect();
        assert_eq!(ids, ["server", "loud", "per-page", "order"]);

        let enter = |id: &str, words: &str| {
            page.change(id.into(), SettingEntry::Words { words: words.into() })
        };
        let error = enter("server", "http://gamma.test").unwrap_err();
        assert!(error.to_string().starts_with("The server needs HTTPS."), "{error}");
        assert!(enter("per-page", "1000").is_err());
        enter("server", "gamma.test:8443/login").unwrap();
        enter("per-page", "30").unwrap();
        page.change("loud".into(), SettingEntry::Switch { on: true }).unwrap();
        page.change("order".into(), SettingEntry::Choice { id: "old".into() }).unwrap();
        let controls: Vec<_> = page.read().settings.into_iter().map(|row| row.control).collect();
        let is_field = |control: &SettingControl, expected: &str| matches!(control, SettingControl::Field { words, .. } if words == expected);
        assert!(is_field(&controls[0], "https://gamma.test:8443"));
        assert_eq!(controls[1], SettingControl::Switch { on: true });
        assert!(is_field(&controls[2], "30"));
        assert!(
            matches!(&controls[3], SettingControl::Choice { chosen, .. } if chosen == "Oldest")
        );

        let address = "https://gamma.test:8443/tokens".into();
        assert_eq!(page.read().account.way, Some(LoginWay::Token { address }));
        page.log_in_with_token("wrong".into());
        let refused = wait(&page, &changes).problem.unwrap();
        assert!(refused.starts_with("Gamma doesn't accept this token."), "{refused}");
        page.log_in_with_token(" good ".into());
        assert!(wait(&page, &changes).logged_in);

        // The lists notice it.
        list.refresh();
        lists.wait(|| (sites(&list) > 0).then_some(()));

        // Another server doesn't get the token.
        enter("server", "elsewhere.test").unwrap();
        assert!(!page.read().account.logged_in);
    }
}
