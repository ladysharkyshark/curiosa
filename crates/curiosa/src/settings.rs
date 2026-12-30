//! The page with the settings.

use std::fmt;
use std::path::PathBuf;

use curiosa_core::{Core, Library, l10n, project};
use curiosa_video::ColorSupport;
use iced::widget::{
    button, column, container, operation, pick_list, row, scrollable, space, text, text_input,
};
use iced::{Border, Center, Fill, Task, Theme, border, padding};
use rfd::AsyncFileDialog;

use crate::accounts::{self, Accounts};
use crate::licenses::{self, Licenses};
use crate::plugins::Plugins;
use crate::site::{self, Options};
use crate::{Element, SCROLL, colors, downloads, lock, look, reach, watch};

/// Narrower pages have everything below each other.
const TWO_COLUMNS: f32 = 760.0;
/// How much is left of the color of what doesn't work.
const FAINT: f32 = 0.45;
/// The field for a new password.
const PASSWORD: &str = "new password";

/// Each key, and what it does.
fn keys() -> [(String, String); 20] {
    [
        (l10n().key_space(), l10n().key_does_play()),
        ("← →".into(), l10n().key_does_skip()),
        ("↑ ↓".into(), l10n().key_does_volume()),
        ("↑ ↓".into(), l10n().key_does_shorts()),
        ("M".into(), l10n().key_does_mute()),
        ("F".into(), l10n().key_does_fullscreen()),
        ("< >".into(), l10n().key_does_speed()),
        ("C".into(), l10n().subtitles()),
        ("Q".into(), l10n().quality()),
        ("N".into(), l10n().key_does_next()),
        ("/".into(), l10n().search()),
        ("R".into(), l10n().key_does_load()),
        ("S".into(), l10n().subscribe()),
        ("P".into(), l10n().key_does_playlist()),
        ("D".into(), l10n().download()),
        ("I".into(), l10n().key_does_incognito()),
        ("L".into(), l10n().key_does_lock()),
        (l10n().key_tab(), l10n().key_does_tab()),
        (l10n().key_escape(), l10n().back()),
        ("?".into(), l10n().key_does_help()),
    ]
}

#[derive(Debug, Clone)]
pub enum Message {
    Tab(Tab),
    /// Opens the page of a site, or goes back to all of them.
    Open(Option<String>),
    /// Opens an address in the browser.
    Website(&'static str),
    /// Opens the page with the licenses.
    Licenses,
    License(licenses::Message),
    /// Turns a site on or off.
    Site(String, bool),
    Remember(bool),
    StartIncognito(bool),
    /// Starts to set a password, or to remove it.
    EditLock(bool),
    Password(String),
    PasswordAgain(String),
    SavePassword,
    /// Why the lock did not change, if it didn't.
    LockChanged(Result<(), String>),
    LockAway(bool),
    MaxHeight(Limit),
    Previews(bool),
    Colors(colors::Switch, bool),
    HideAi(bool),
    DownloadHeight(Limit),
    AtOnce(usize),
    /// Asks for the folder of the downloads.
    AskFolder,
    Folder(Option<PathBuf>),
    Export,
    Import,
    /// What to tell afterwards.
    Done(Option<Result<String, String>>),
    Ask(bool),
    DeleteAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Sites,
    Privacy,
    Keys,
    About,
}

#[derive(Default)]
pub struct Settings {
    pub scroll: f32,
    pub tab: Tab,
    /// The site whose page is open below [`Tab::Sites`].
    pub site: Option<String>,
    /// The page below [`Tab::About`], if it is open.
    licenses: Option<Licenses>,
    asking: bool,
    /// While someone sets or removes the password.
    password: Option<Password>,
    /// What came of the last export, import or deletion.
    told: Option<Result<String, String>>,
}

#[derive(Default)]
struct Password {
    typed: String,
    again: String,
    saving: bool,
    problem: Option<String>,
}

impl Settings {
    pub fn update(&mut self, message: Message, library: &Library) -> Task<crate::Message> {
        let change = |change: &dyn Fn(&mut curiosa_core::Settings)| {
            watch::log_problem(library.change_settings(change));
        };
        match message {
            Message::Tab(tab) => {
                self.tab = tab;
                self.site = None;
                self.licenses = None;
            }
            Message::Open(site) => {
                self.site = site;
                self.licenses = None;
                let shown = crate::Message::Accounts(accounts::Message::Shown);
                return Task::batch([to_top(), Task::done(shown)]);
            }
            Message::Website(address) => downloads::show(address),
            Message::Licenses => {
                self.licenses = Licenses::read();
                return to_top();
            }
            Message::License(message) => {
                if let Some(licenses) = &mut self.licenses {
                    licenses.update(message);
                }
            }
            Message::Site(site, on) => {
                change(&|settings| toggle(&mut settings.sites_off, &site, !on));
            }
            Message::Remember(remember) => change(&|settings| settings.history_paused = !remember),
            Message::StartIncognito(on) => change(&|settings| settings.set_starts_incognito(on)),
            Message::EditLock(edit) => {
                self.password = edit.then(Password::default);
                if edit {
                    return operation::focus(PASSWORD);
                }
            }
            Message::Password(words) => {
                if let Some(password) = &mut self.password {
                    password.typed = words;
                    password.problem = None;
                }
            }
            Message::PasswordAgain(words) => {
                if let Some(password) = &mut self.password {
                    password.again = words;
                    password.problem = None;
                }
            }
            Message::SavePassword => {
                if let Some(password) = &mut self.password {
                    return password.save(library.clone());
                }
            }
            Message::LockChanged(Ok(())) => self.password = None,
            Message::LockChanged(Err(problem)) => {
                if let Some(password) = &mut self.password {
                    password.saving = false;
                    password.problem = Some(problem);
                }
            }
            Message::LockAway(away) => {
                watch::log_problem(lock::set_away(library, away));
            }
            Message::MaxHeight(limit) => change(&|settings| settings.max_height = limit.0),
            Message::HideAi(on) => change(&|settings| settings.hide_ai = on),
            Message::Colors(which, on) => change(&|settings| which.set(settings, on)),
            Message::Previews(on) => change(&|settings| settings.set_previews(on)),
            Message::DownloadHeight(limit) => {
                change(&|settings| settings.download_height = limit.0)
            }
            Message::AtOnce(count) => change(&|settings| settings.downloads_at_once = count),
            Message::AskFolder => {
                let ask = async {
                    let folder = AsyncFileDialog::new().pick_folder().await?;
                    Some(folder.path().to_owned())
                };
                return Task::perform(ask, |folder| {
                    crate::Message::Settings(Message::Folder(folder))
                });
            }
            // Nobody chose one.
            Message::Folder(None) => {}
            Message::Folder(folder) => {
                change(&|settings| settings.download_folder.clone_from(&folder));
            }
            Message::Export => return done(export(library.clone())),
            Message::Import => return done(import(library.clone())),
            // Nobody chose a file.
            Message::Done(None) => {}
            Message::Done(told) => self.told = told,
            Message::Ask(asking) => self.asking = asking,
            Message::DeleteAll => {
                self.asking = false;
                self.told = Some(match library.delete_everything() {
                    Ok(()) => Ok(l10n().deleted_everything()),
                    Err(error) => Err(l10n().deleted_not_everything(error.to_string())),
                });
            }
        }
        Task::none()
    }

    /// Whether "back" leads to one of the tabs.
    pub fn has_page_open(&self) -> bool {
        self.site.is_some() || self.licenses.is_some()
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        core: &'a Core,
        options: &'a Options,
        accounts: &'a Accounts,
        plugins: &'a Plugins,
        colors: Option<ColorSupport>,
    ) -> Element<'a> {
        let tabs = [
            (Tab::Sites, l10n().sites()),
            (Tab::Privacy, l10n().privacy_tab()),
            (Tab::Keys, l10n().keys_tab()),
            (Tab::About, l10n().about_tab()),
        ];
        let tabs = tabs.map(|(tab, words)| {
            let chosen = tab == self.tab;
            let font = if chosen { look::BOLD } else { look::FONT };
            let words = container(text(words).size(17).font(font)).center_y(Fill);
            let button = button(words).height(look::HEIGHT).padding(0).style(if chosen {
                look::link
            } else {
                look::plain
            });
            let button = reach::button(button, Some(message(Message::Tab(tab))));
            let line = container(space()).width(Fill).height(3).style(move |theme: &Theme| {
                if chosen {
                    container::background(theme.palette().primary)
                } else {
                    container::Style::default()
                }
            });
            // As wide as the words.
            iced::widget::stack![button]
                .push(container(line).height(Fill).align_y(iced::Bottom))
                .into()
        });
        let incognito = core.library().incognito().then(|| {
            let words = if self.site.is_some() {
                l10n().incognito_site()
            } else if self.tab == Tab::Sites {
                // Plugins say nothing about what someone watches.
                l10n().incognito_sites()
            } else {
                l10n().incognito_changes()
            };
            look::notice(&words, None)
        });
        let content = match self.tab {
            Tab::Sites => match &self.site {
                Some(id) => site::view(width, core, id, options, accounts, plugins),
                None => plugins.view(width, core),
            },
            Tab::Privacy => self.privacy(width, core.library()),
            Tab::Keys => playback(width, core, colors),
            Tab::About => match &self.licenses {
                Some(licenses) => licenses.view(),
                None => about(),
            },
        };
        column![
            look::heading(l10n().settings(), 30.0),
            row(tabs).spacing(28).wrap(),
            incognito,
            content
        ]
        .spacing(14)
        .padding(padding::vertical(26))
        .into()
    }

    fn privacy<'a>(&'a self, width: f32, library: &Library) -> Element<'a> {
        let settings = library.settings();
        let start = settings.starts_incognito();
        let locked = lock::is_set(library);
        let privacy = column![
            look::heading(l10n().privacy(), 22.0),
            setting(
                l10n().setting_lock(),
                l10n().setting_lock_details(),
                // What is set incognito would be gone afterwards, and with it the password.
                switch(locked, !library.incognito(), |_| message(Message::EditLock(true))),
            ),
            self.password.as_ref().map(|password| password.view(locked)),
            locked.then(|| {
                setting(
                    l10n().setting_lock_away(),
                    l10n().setting_lock_away_details(),
                    switch(lock::locks_away(library), true, |on| message(Message::LockAway(on))),
                )
            }),
            setting(
                l10n().setting_remember(),
                l10n().setting_remember_details(),
                switch(!settings.history_paused, true, |on| message(Message::Remember(on))),
            ),
            setting(
                l10n().setting_start_incognito(),
                l10n().setting_start_incognito_details(),
                switch(start, true, |on| message(Message::StartIncognito(on))),
            ),
        ];

        let told = self.told.as_ref().map(|told| match told {
            Ok(words) => text(words),
            Err(words) => text(words).style(text::warning),
        });
        let button = |words: String, press| {
            let button = look::filled(words, look::MEDIUM).style(look::secondary);
            reach::button(button, Some(message(press)))
        };
        let asking = self.asking.then(|| {
            look::question(
                &l10n().delete_everything_question(),
                l10n().delete_everything(),
                message(Message::DeleteAll),
                message(Message::Ask(false)),
            )
        });
        let backup = column![
            look::heading(l10n().backup(), 22.0),
            setting(
                l10n().export(),
                l10n().export_details(),
                button(l10n().export(), Message::Export),
            ),
            setting(
                l10n().import(),
                l10n().import_details(),
                button(l10n().import(), Message::Import),
            ),
            told,
            container(look::heading(l10n().delete(), 22.0)).padding(padding::top(14)),
            setting(
                l10n().setting_delete(),
                l10n().setting_delete_details(),
                button(l10n().delete_ask(), Message::Ask(true)),
            ),
            asking,
        ];
        columns(width, privacy.into(), backup.into())
    }
}

impl Password {
    /// Removes the password if there is one, or else sets this one.
    fn save(&mut self, library: Library) -> Task<crate::Message> {
        let set = !lock::is_set(&library);
        if self.saving || self.typed.is_empty() {
            return Task::none();
        }
        if set && self.typed != self.again {
            self.problem = Some(l10n().password_different());
            return Task::none();
        }
        self.saving = true;
        let password = self.typed.clone();
        let work = move || {
            if set {
                return lock::set(&library, &password);
            }
            if !lock::is_right(&library, &password) {
                return Err(l10n().password_wrong());
            }
            lock::remove(&library).map_err(|error| l10n().lock_not_changed(error.to_string()))
        };
        Task::perform(blocking(work), |result| message(Message::LockChanged(result)))
    }

    fn view(&self, locked: bool) -> Element<'_> {
        let field = |label: String, words, id: &'static str, typed: fn(String) -> Message| {
            let field = text_input(&label, words)
                .id(id)
                .secure(true)
                .on_input(move |words| message(typed(words)))
                .on_submit(message(Message::SavePassword))
                .size(17)
                .padding([12, 14])
                .style(look::field);
            container(field)
                .style(|theme: &Theme| container::background(theme.palette().background))
        };
        let label = if locked { l10n().password_yours() } else { l10n().password_new() };
        let first = field(label, &self.typed, PASSWORD, Message::Password);
        let again = (!locked)
            .then(|| field(l10n().password_again(), &self.again, "again", Message::PasswordAgain));
        let help = match &self.problem {
            Some(problem) => text(problem).style(text::warning),
            None if locked => text(l10n().lock_off_help()),
            None => text(l10n().password_help()),
        };
        let save = if locked { l10n().lock_off() } else { l10n().password_set() };
        let ready = !self.saving && !self.typed.is_empty();
        let save = look::filled(save, look::BOLD)
            .style(look::primary)
            .on_press_maybe(ready.then_some(message(Message::SavePassword)));
        let cancel =
            look::words_button(l10n().cancel()).on_press(message(Message::EditLock(false)));
        let buttons = row![help.width(Fill), cancel, save].spacing(16).align_y(Center);
        let content = column![first, again, buttons].spacing(8);
        container(content.padding(12)).style(look::panel).into()
    }
}

/// Opens the page of a site, or goes back to all of them.
pub fn open(site: Option<String>) -> crate::Message {
    message(Message::Open(site))
}

fn to_top() -> Task<crate::Message> {
    operation::scroll_to(SCROLL, scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
}

/// Puts a site into a list, or takes it out.
pub fn toggle(sites: &mut Vec<String>, site: &str, on: bool) {
    sites.retain(|other| other != site);
    if on {
        sites.push(site.into());
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Settings(message)
}

fn columns<'a>(width: f32, left: Element<'a>, right: Element<'a>) -> Element<'a> {
    if width < TWO_COLUMNS {
        return column![left, right].spacing(24).into();
    }
    row![container(left).width(Fill), container(right).width(Fill)].spacing(48).into()
}

fn about<'a>() -> Element<'a> {
    let button = |words: String, press| {
        let button = look::filled(words, look::MEDIUM).style(look::secondary);
        reach::button(button, Some(message(press)))
    };
    let page = |title: String, details: String, address| {
        setting(title, details, button(l10n().open(), Message::Website(address)))
    };
    // Only what is installed has them. `licenses.sh` takes too long for every build.
    let licenses = Licenses::exist().then(|| {
        let show = button(l10n().licenses_open(), Message::Licenses);
        setting(l10n().licenses(), l10n().licenses_details(), show)
    });
    let content = column![
        look::name(48.0),
        // For people who report a problem.
        text(l10n().about_version(env!("CARGO_PKG_VERSION"))),
        text(l10n().no_statistics()).style(text::secondary),
        page(l10n().news(), l10n().news_details(), project::NEWS),
        page(l10n().source_code(), l10n().source_code_details(), project::SOURCE),
        page(l10n().report_problem(), l10n().report_problem_details(), project::PROBLEM),
        page(l10n().report_security(), l10n().report_security_details(), project::SECURITY),
        licenses,
    ];
    // Otherwise the buttons are far from their words.
    container(content).max_width(TWO_COLUMNS).into()
}

/// The best quality to play, or `None` for the best that there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit(Option<u32>);

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(height) => f.write_str(&l10n().height(height)),
            None => f.write_str(&l10n().automatic()),
        }
    }
}

fn playback<'a>(width: f32, core: &Core, colors: Option<ColorSupport>) -> Element<'a> {
    let settings = core.library().settings();
    let limits = [None, Some(2160), Some(1440), Some(1080), Some(720), Some(480)].map(Limit);
    let limit = |now, choose: fn(Limit) -> Message| {
        pick_list(limits, Some(Limit(now)), move |limit| message(choose(limit)))
            .font(look::BOLD)
            .padding([10, 14])
            .style(look::choices)
            .menu_style(look::menu)
    };
    let at_once = pick_list([1, 2, 3, 4], Some(settings.downloads_at_once), |count| {
        message(Message::AtOnce(count))
    });
    let at_once =
        at_once.font(look::BOLD).padding([10, 14]).style(look::choices).menu_style(look::menu);
    let folder = look::filled(l10n().change(), look::MEDIUM).style(look::secondary);
    let folder = reach::button(folder, Some(message(Message::AskFolder)));
    let playback = column![
        look::heading(l10n().playback(), 22.0),
        setting(
            l10n().setting_quality(),
            l10n().setting_quality_details(),
            limit(settings.max_height, Message::MaxHeight),
        ),
        colors::view(&settings, colors),
        setting(
            l10n().setting_previews(),
            l10n().setting_previews_details(),
            switch(settings.previews(), true, |on| message(Message::Previews(on))),
        ),
        setting(
            l10n().setting_hide_ai(),
            l10n().setting_hide_ai_details(),
            switch(settings.hide_ai, true, |on| message(Message::HideAi(on))),
        ),
        container(look::heading(l10n().downloads(), 22.0)).padding(padding::top(14)),
        setting(l10n().setting_folder(), downloads::folder(core).display().to_string(), folder),
        setting(
            l10n().setting_download_quality(),
            l10n().setting_download_quality_details(),
            limit(settings.download_height, Message::DownloadHeight),
        ),
        setting(l10n().setting_at_once(), l10n().setting_at_once_details(), at_once),
    ];
    let keys = keys().into_iter().map(|(key, what)| {
        let key = container(text(key).font(look::BOLD)).center_x(70).center_y(30);
        row![key.style(look::panel), text(what)].spacing(16).align_y(Center).into()
    });
    let keys = column![look::heading(l10n().keys(), 22.0), column(keys).spacing(8)].spacing(12);
    columns(width, playback.into(), keys.into())
}

pub fn setting<'a>(
    title: impl text::IntoFragment<'a>,
    details: impl text::IntoFragment<'a>,
    control: impl Into<Element<'a>>,
) -> Element<'a> {
    setting_that(true, title, details, control)
}

/// The same, but its title is faint if it doesn't work here. The details have to say why.
pub fn setting_that<'a>(
    works: bool,
    title: impl text::IntoFragment<'a>,
    details: impl text::IntoFragment<'a>,
    control: impl Into<Element<'a>>,
) -> Element<'a> {
    let details = details.into_fragment();
    let details = (!details.is_empty()).then(|| text(details).style(text::secondary));
    let title = text(title).size(17).font(look::BOLD).style(move |theme: &Theme| {
        let color = theme.palette().text;
        text::Style { color: (!works).then(|| color.scale_alpha(FAINT)) }
    });
    let about = column![title, details];
    row![about.width(Fill), control.into()].spacing(20).align_y(Center).padding([12, 0]).into()
}

/// A square switch, and what it does with its new state. It is faint if it doesn't work.
pub fn switch<'a>(on: bool, works: bool, change: impl Fn(bool) -> crate::Message) -> Element<'a> {
    let strength = if works { 1.0 } else { FAINT };
    let knob = container(space()).width(14).height(14).style(move |theme: &Theme| {
        let palette = theme.extended_palette();
        let color = if on { palette.primary.base.text } else { palette.secondary.base.color };
        container::background(color.scale_alpha(strength))
    });
    let knob = container(knob).width(Fill).height(Fill).padding(5);
    let knob = if on { knob.align_right(Fill) } else { knob };
    let button = button(knob).width(44).height(24).padding(0).style(move |theme: &Theme, _| {
        let palette = theme.extended_palette();
        let style = button::Style::default();
        if on {
            return style.with_background(palette.primary.base.color.scale_alpha(strength));
        }
        let color = palette.secondary.base.color.scale_alpha(strength);
        let border = Border { color, width: 2.0, ..border::rounded(0) };
        button::Style { border, ..style }
    });
    reach::button(button, works.then(|| change(!on)))
}

fn done(
    work: impl Future<Output = Option<Result<String, String>>> + Send + 'static,
) -> Task<crate::Message> {
    Task::perform(work, |told| message(Message::Done(told)))
}

/// Something that failed, as words.
type Told<T> = Result<T, String>;

async fn export(library: Library) -> Option<Told<String>> {
    let day = jiff::ZonedDateTime::now().date();
    // Without a name that says what it is, because others can see the folder.
    let dialog = AsyncFileDialog::new().set_file_name(format!("curiosa-{day}.json"));
    let file = dialog.save_file().await?;
    let work = move || -> Told<String> {
        let export = library.export().map_err(|error| l10n().export_failed(error.to_string()))?;
        write_private(file.path(), &export)
            .map_err(|error| l10n().export_not_written(error.to_string()))?;
        Ok(l10n().export_done())
    };
    Some(blocking(work).await)
}

/// Only this user can read a new file.
fn write_private(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    let mut file = options.write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()
}

async fn import(library: Library) -> Option<Told<String>> {
    let file = AsyncFileDialog::new().add_filter("JSON", &["json"]).pick_file().await?;
    let work = move || -> Told<String> {
        let export = std::fs::read_to_string(file.path())
            .map_err(|error| l10n().import_not_read(error.to_string()))?;
        let added =
            library.import(&export).map_err(|error| l10n().import_failed(error.to_string()))?;
        Ok(l10n().imported(added.history, added.subscriptions, added.niches, added.playlist_videos))
    };
    Some(blocking(work).await)
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Told<T> + Send + 'static) -> Told<T> {
    let result = tokio::task::spawn_blocking(work).await;
    result.unwrap_or_else(|_| Err(l10n().mistake_in_curiosa()))
}
