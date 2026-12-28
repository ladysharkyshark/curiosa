//! The accounts of the sites, which are a part of the settings.

use curiosa_core::types::{Features, Info};
use curiosa_core::{Core, InstalledBrowser, LoginError, installed_browsers, l10n};
use iced::widget::{column, container, row, text};
use iced::{Center, Fill, Task};

use crate::{Element, downloads, look, reach, site, watch, words};

#[derive(Debug, Clone)]
pub enum Message {
    /// Looks for browsers.
    Shown,
    /// Copies the login for a site from a browser.
    LogIn(String, InstalledBrowser),
    /// Someone types or pastes a token for a site.
    Token(String, String),
    /// Uses that token.
    LogInWithToken(String),
    /// Opens the page where someone makes a token.
    Open(String),
    /// Why it did not work, if it didn't.
    LoggedIn(String, Result<(), String>),
    LogOut(String),
    /// Follows everyone here whom someone follows on the site.
    Copy(String),
    Copied(String, Result<String, String>),
}

/// This is not part of a page, because logging in goes on when someone leaves the settings.
#[derive(Default)]
pub struct Accounts {
    browsers: Vec<InstalledBrowser>,
    /// A token that someone is entering, and for which site.
    token: Option<(String, String)>,
    /// The site that something waits for.
    busy: Option<String>,
    /// What came of the last thing, and for which site.
    told: Option<(String, Result<String, String>)>,
}

impl Accounts {
    /// Also says whether the lists have to be loaded again, because the sites show something else.
    pub fn update(&mut self, message: Message, core: &Core) -> (Task<crate::Message>, bool) {
        let mut changed = false;
        let task = match message {
            Message::Shown => {
                self.browsers = installed_browsers();
                Task::none()
            }
            Message::LogIn(site, browser) => {
                self.busy = Some(site.clone());
                self.told = None;
                let name = core.site_name(&site);
                let account = core.log_in_from(&site, &browser);
                Task::perform(account, move |result| {
                    let result = result.map(|_| ()).map_err(|error| {
                        log::info!("{site}: the login failed");
                        explain(&name, Some(browser.name), &error)
                    });
                    crate::Message::Accounts(Message::LoggedIn(site.clone(), result))
                })
            }
            Message::Token(site, token) => {
                self.told = None;
                self.token = Some((site, token));
                Task::none()
            }
            Message::LogInWithToken(site) => {
                let token = self.token.as_ref().filter(|(other, _)| *other == site);
                let Some((_, token)) = token.filter(|_| self.busy.is_none()) else {
                    return (Task::none(), false);
                };
                self.busy = Some(site.clone());
                self.told = None;
                let name = core.site_name(&site);
                Task::perform(core.log_in_with_token(&site, token), move |result| {
                    let result = result.map(|_| ()).map_err(|error| {
                        log::info!("{site}: the login with a token failed");
                        match &error {
                            LoginError::NotLoggedIn => l10n().token_refused(&name),
                            error => explain(&name, None, error),
                        }
                    });
                    crate::Message::Accounts(Message::LoggedIn(site.clone(), result))
                })
            }
            Message::Open(address) => {
                downloads::show(address);
                Task::none()
            }
            Message::LoggedIn(site, result) => {
                self.busy = None;
                if result.is_ok() {
                    // It is a secret, and not needed any more.
                    self.token = None;
                }
                changed = result.is_ok();
                self.told = result.err().map(|why| (site, Err(why)));
                Task::none()
            }
            Message::LogOut(site) => {
                self.told = None;
                changed = watch::log_problem(core.library().log_out(&site)).is_some();
                Task::none()
            }
            Message::Copy(site) => {
                self.busy = Some(site.clone());
                self.told = None;
                let name = core.site_name(&site);
                Task::perform(core.copy_subscriptions(&site), move |result| {
                    let result = match result {
                        Ok(copied) if copied.missing.is_empty() && copied.stopped.is_none() => {
                            Ok(words::copied(&name, &copied))
                        }
                        // As a warning.
                        Ok(copied) => Err(words::copied(&name, &copied)),
                        Err(error) => Err(explain(&name, None, &error)),
                    };
                    crate::Message::Accounts(Message::Copied(site.clone(), result))
                })
            }
            Message::Copied(site, result) => {
                self.busy = None;
                self.told = Some((site, result));
                Task::none()
            }
        };
        (task, changed)
    }

    /// The account of one site.
    pub fn view<'a>(&'a self, core: &Core, site: &Info) -> Element<'a> {
        let id = &site.id;
        let logins = watch::log_problem(core.library().logins()).unwrap_or_default();
        let account = logins.into_iter().find(|login| login.site == *id).map(|login| login.account);
        let incognito = core.library().incognito();
        // One thing at a time.
        let free = self.busy.is_none() && !incognito;
        let token_page = core.token_page(id);
        let button = |words: String, press| -> Element<'a> {
            reach::button(look::words_button(words), free.then(|| message(press)))
        };
        let (state, buttons) = if let Some(account) = &account {
            let paid = account.premium;
            let copy = site.features.contains(Features::SUBSCRIPTIONS);
            let copy = copy.then(|| button(l10n().copy_subscriptions(), Message::Copy(id.clone())));
            let out = button(l10n().log_out(), Message::LogOut(id.clone()));
            let state = match &account.name {
                name if name.is_empty() => l10n().logged_in(paid),
                name => l10n().logged_in_as(paid, name),
            };
            (state, copy.into_iter().chain([out]).collect())
        } else if !site.features.contains(Features::ACCOUNT) {
            (l10n().login_impossible(), vec![])
        } else if core.needs_server(id) {
            (l10n().login_needs_server(), vec![])
        } else if incognito {
            (l10n().login_not_incognito(), vec![])
        } else if let Some(page) = &token_page {
            let page = message(Message::Open(page.clone()));
            let open = look::filled(l10n().make_token(), look::MEDIUM).style(look::secondary);
            let state = l10n().make_token_where(&site.name);
            (state, vec![reach::button(open, Some(page))])
        } else if self.browsers.is_empty() {
            (l10n().no_browser(), vec![])
        } else {
            let buttons = self.browsers.iter().map(|browser| {
                let press = Message::LogIn(id.clone(), browser.clone());
                let button = look::filled(l10n().copy_from(browser.name), look::MEDIUM);
                reach::button(button.style(look::secondary), free.then(|| message(press)))
            });
            (l10n().copy_login(), buttons.collect::<Vec<Element<'a>>>())
        };
        let state =
            if self.busy.as_ref() == Some(id) { l10n().asking_site(&site.name) } else { state };
        let told = self.told.as_ref().filter(|(about, _)| about == id);
        let told = told.map(|(_, told)| match told {
            Ok(words) => text(words),
            Err(words) => text(words).style(text::warning),
        });
        let ready = account.is_none() && !incognito && !core.needs_server(id);
        let field = token_page.filter(|_| ready).map(|_| {
            let token = self.token.as_ref().filter(|(other, _)| other == id);
            let token = token.map_or("", |(_, token)| token);
            let (typed, log_in) = (id.clone(), message(Message::LogInWithToken(id.clone())));
            let field = site::field(&l10n().paste_token(), token, true)
                .on_submit(log_in.clone())
                .on_input(move |token| message(Message::Token(typed.clone(), token)));
            let can = free && !token.trim().is_empty();
            let button = look::filled(l10n().log_in(), look::BOLD).style(look::primary);
            row![site::boxed(field).width(Fill), reach::button(button, can.then_some(log_in))]
                .spacing(8)
        });
        let kept = site.features.contains(Features::ACCOUNT).then(|| {
            let needed = site.features.contains(Features::NEEDS_ACCOUNT);
            let first = if needed { l10n().account_needed() } else { l10n().account_optional() };
            let with_token = site.token_page.is_some();
            let kept = if with_token { l10n().token_kept() } else { l10n().login_kept() };
            text(format!("{first} {kept}")).style(text::secondary)
        });
        let about = column![text(state).size(17), told].spacing(3);
        let buttons = row(buttons).spacing(16).align_y(Center).wrap();
        let content = row![about.width(Fill), buttons].spacing(20).align_y(Center);
        let content = container(content).padding([10, 18]).width(Fill).style(look::panel);
        column![content, field, kept].spacing(8).into()
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Accounts(message)
}

fn explain(site: &str, browser: Option<&str>, error: &LoginError) -> String {
    let browser = browser.map_or_else(|| l10n().your_browser(), str::to_owned);
    match error {
        LoginError::NotLoggedIn => l10n().nobody_logged_in(site, browser),
        LoginError::Browser(why) => l10n().login_not_read(browser, why),
        LoginError::Site(error) => words::error(site, error),
        LoginError::Library(error) => l10n().not_saved(error.to_string()),
    }
}
