//! The accounts of the sites, which are a part of the settings.

use curiosa_core::types::Features;
use curiosa_core::{Core, InstalledBrowser, LoginError, installed_browsers};
use iced::widget::{column, container, row, text};
use iced::{Center, Fill, Task};

use crate::{Element, look, watch, words};

#[derive(Debug, Clone)]
pub enum Message {
    /// Looks for browsers.
    Shown,
    /// Copies the login for a site from a browser.
    LogIn(String, InstalledBrowser),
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
                let name = core.site_name(&site).to_owned();
                let account = core.log_in_from(&site, &browser);
                Task::perform(account, move |result| {
                    let result = result.map(|_| ()).map_err(|error| {
                        log::info!("{site}: the login failed");
                        explain(&name, Some(browser.name), &error)
                    });
                    crate::Message::Accounts(Message::LoggedIn(site.clone(), result))
                })
            }
            Message::LoggedIn(site, result) => {
                self.busy = None;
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
                let name = core.site_name(&site).to_owned();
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

    pub fn view<'a>(&'a self, core: &'a Core) -> Element<'a> {
        let about = "Accounts are optional. Curiosa only reads from them, such as your \
                     subscriptions, favourites and paid videos. It never likes, comments or follows \
                     on a site for you.";
        let kept = "Curiosa copies the login from your browser, and keeps it on this computer without \
                    encryption. Exports leave it out, and plugins never see it.";
        let sites = core.sites().iter().map(|site| self.site(core, site.info()));
        column![
            container(text(about).size(17)).max_width(640),
            column(sites).spacing(6),
            text(kept).style(text::secondary),
        ]
        .spacing(18)
        .into()
    }

    fn site<'a>(&'a self, core: &'a Core, site: &'a curiosa_core::types::Info) -> Element<'a> {
        let id = &site.id;
        let logins = watch::log_problem(core.library().logins()).unwrap_or_default();
        let account = logins.into_iter().find(|login| login.site == *id).map(|login| login.account);
        let incognito = core.library().incognito();
        // One thing at a time.
        let free = self.busy.is_none() && !incognito;
        let button = |words: &'static str, press| {
            look::words_button(words).on_press_maybe(free.then(|| message(press)))
        };
        let (state, buttons) = if let Some(account) = &account {
            let paid = if account.premium { ", with a paid account" } else { "" };
            let copy = site.features.contains(Features::SUBSCRIPTIONS);
            let copy =
                copy.then(|| button("Copy my subscriptions", Message::Copy(id.clone())).into());
            let out = button("Log out", Message::LogOut(id.clone())).into();
            let state = match &account.name {
                name if name.is_empty() => format!("Logged in{paid}"),
                name => format!("Logged in as {name}{paid}"),
            };
            (state, copy.into_iter().chain([out]).collect())
        } else if !site.features.contains(Features::ACCOUNT) {
            ("Curiosa can't log in to this site yet".into(), vec![])
        } else if incognito {
            ("Not possible while incognito".into(), vec![])
        } else if self.browsers.is_empty() {
            ("There is no browser here to copy a login from".into(), vec![])
        } else {
            let buttons = self.browsers.iter().map(|browser| {
                let press = Message::LogIn(id.clone(), browser.clone());
                look::filled(format!("Copy from {}", browser.name), look::MEDIUM)
                    .style(look::secondary)
                    .on_press_maybe(free.then(|| message(press)))
                    .into()
            });
            let state = "Log in to the site in your browser, then copy the login from there";
            (state.into(), buttons.collect::<Vec<Element<'_>>>())
        };
        let state =
            if self.busy.as_ref() == Some(id) { format!("Asking {}…", site.name) } else { state };
        let told = self.told.as_ref().filter(|(about, _)| about == id);
        let told = told.map(|(_, told)| match told {
            Ok(words) => text(words),
            Err(words) => text(words).style(text::warning),
        });
        let about = column![look::heading(&site.name, 19.0), text(state), told].spacing(3);
        let buttons = row(buttons).spacing(16).align_y(Center).wrap();
        let content = row![about.width(Fill), buttons].spacing(20).align_y(Center);
        container(content).padding([10, 18]).width(Fill).style(look::panel).into()
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Accounts(message)
}

fn explain(site: &str, browser: Option<&str>, error: &LoginError) -> String {
    let browser = browser.unwrap_or("your browser");
    match error {
        LoginError::NotLoggedIn => format!(
            "Nobody is logged in to {site} in {browser}. Log in to the site there, and then try \
             again."
        ),
        LoginError::Browser(why) => format!("Couldn't read the login from {browser}: {why}."),
        LoginError::Site(error) => words::error(site, error),
        LoginError::Library(error) => error.to_string(),
    }
}
