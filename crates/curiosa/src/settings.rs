//! The page with the settings.

use std::fmt;
use std::path::PathBuf;

use curiosa_core::{Core, Library, LibraryError, PlaylistId};
use iced::widget::{
    button, column, container, operation, pick_list, row, scrollable, space, text, text_input,
};
use iced::{Border, Center, Fill, Task, Theme, border, padding};
use rfd::AsyncFileDialog;

use crate::accounts::{self, Accounts};
use crate::plugins::Plugins;
use crate::site::{self, Options};
use crate::{Element, SCROLL, downloads, lock, look, preview, reach, watch};

/// Narrower pages have everything below each other.
const TWO_COLUMNS: f32 = 760.0;
/// The field for a new password.
const PASSWORD: &str = "new password";
/// The key of this app's own setting in the library.
const START_INCOGNITO: &str = "start_incognito";

const KEYS: [(&str, &str); 19] = [
    ("Space", "Play or pause"),
    ("← →", "Back or forward 10 seconds"),
    ("↑ ↓", "Volume"),
    ("M", "Mute"),
    ("F", "Fullscreen"),
    ("< >", "Slower or faster"),
    ("C", "Subtitles"),
    ("Q", "Quality"),
    ("N", "Next video of a playlist"),
    ("/", "Search"),
    ("R", "Load a list again"),
    ("S", "Subscribe"),
    ("P", "Add to a playlist"),
    ("D", "Download"),
    ("I", "Go or leave incognito"),
    ("L", "Lock"),
    ("Tab", "Go to the next button in the settings"),
    ("Esc", "Back"),
    ("?", "Show these keys"),
];

#[derive(Debug, Clone)]
pub enum Message {
    Tab(Tab),
    /// Opens the page of a site, or goes back to all of them.
    Open(Option<String>),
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
    /// Lets the videos be recommended again that someone wasn't interested in.
    ClearNotInterested,
    DeleteAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Sites,
    Privacy,
    Keys,
}

#[derive(Default)]
pub struct Settings {
    pub scroll: f32,
    pub tab: Tab,
    /// The site whose page is open below [`Tab::Sites`].
    pub site: Option<String>,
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

/// Whether the app should be incognito from the start.
pub fn starts_incognito(library: &Library) -> bool {
    library.settings().other.contains_key(START_INCOGNITO)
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
            }
            Message::Open(site) => {
                self.site = site;
                let top =
                    operation::scroll_to(SCROLL, scrollable::AbsoluteOffset { x: 0.0, y: 0.0 });
                let shown = crate::Message::Accounts(accounts::Message::Shown);
                return Task::batch([top, Task::done(shown)]);
            }
            Message::Site(site, on) => {
                change(&|settings| toggle(&mut settings.sites_off, &site, !on));
            }
            Message::Remember(remember) => change(&|settings| settings.history_paused = !remember),
            Message::StartIncognito(start) => change(&|settings| {
                if start {
                    settings.other.insert(START_INCOGNITO.into(), "yes".into());
                } else {
                    settings.other.remove(START_INCOGNITO);
                }
            }),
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
            Message::Previews(on) => change(&|settings| preview::set_on(settings, on)),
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
            Message::ClearNotInterested => {
                watch::log_problem(library.clear_not_interested());
            }
            Message::DeleteAll => {
                self.asking = false;
                self.told = Some(match delete_all(library) {
                    Ok(()) => Ok("Deleted. Curiosa remembers nothing now.".into()),
                    Err(error) => Err(format!("Not everything is deleted. {error}")),
                });
            }
        }
        Task::none()
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        core: &'a Core,
        options: &'a Options,
        accounts: &'a Accounts,
        plugins: &'a Plugins,
    ) -> Element<'a> {
        let tabs = [
            (Tab::Sites, "Sites"),
            (Tab::Privacy, "Privacy and backup"),
            (Tab::Keys, "Playback and keys"),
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
                "You're incognito. Changes of these settings last until you leave, and Curiosa uses \
                 no account."
            } else if self.tab == Tab::Sites {
                // Plugins say nothing about what someone watches.
                "You're incognito. Turning sites on or off only lasts until you leave. Other \
                     changes here stay."
            } else {
                "You're incognito. Changes here last until you leave."
            };
            look::notice(words, None)
        });
        let content = match self.tab {
            Tab::Sites => match &self.site {
                Some(id) => site::view(width, core, id, options, accounts, plugins),
                None => plugins.view(width, core),
            },
            Tab::Privacy => self.privacy(width, core.library()),
            Tab::Keys => playback(width, core),
        };
        column![look::heading("Settings", 30.0), row(tabs).spacing(28).wrap(), incognito, content]
            .spacing(14)
            .padding(padding::vertical(26))
            .into()
    }

    fn privacy<'a>(&'a self, width: f32, library: &Library) -> Element<'a> {
        let settings = library.settings();
        let start = settings.other.contains_key(START_INCOGNITO);
        let locked = lock::is_set(library);
        let privacy = column![
            look::heading("Privacy", 22.0),
            setting(
                "Lock Curiosa",
                "Asks for a password at the start. It keeps others out of the app, but encrypts \
                 nothing",
                // What is set incognito would be gone afterwards, and with it the password.
                switch(locked, !library.incognito(), |_| message(Message::EditLock(true))),
            ),
            self.password.as_ref().map(|password| password.view(locked)),
            locked.then(|| {
                setting(
                    "Lock again when I'm away",
                    "After 5 minutes in other windows, unless a video plays",
                    switch(lock::locks_away(library), true, |on| message(Message::LockAway(on))),
                )
            }),
            setting(
                "Remember what I watch",
                "For the history, to carry on where you stopped, and for recommendations",
                switch(!settings.history_paused, true, |on| message(Message::Remember(on))),
            ),
            setting(
                "Start incognito",
                "Every time Curiosa opens",
                switch(start, true, |on| message(Message::StartIncognito(on))),
            ),
        ];

        let not_interested = watch::log_problem(library.not_interested_count()).unwrap_or(0);
        let told = self.told.as_ref().map(|told| match told {
            Ok(words) => text(words),
            Err(words) => text(words).style(text::warning),
        });
        let button = |words, press| {
            look::filled(words, look::MEDIUM).style(look::secondary).on_press(message(press))
        };
        let asking = self.asking.then(|| {
            look::question(
                "Delete everything that Curiosa remembers? You can't undo that. An export brings \
                 it back.",
                "Delete everything",
                message(Message::DeleteAll),
                message(Message::Ask(false)),
            )
        });
        let privacy = privacy.push((not_interested > 0).then(|| {
            let count = match not_interested {
                1 => "1 video is".into(),
                count => format!("{count} videos are"),
            };
            setting(
                "Not interested",
                format!("{count} never recommended to you, and similar ones less often"),
                button("Forget", Message::ClearNotInterested),
            )
        }));
        let backup = column![
            look::heading("Backup", 22.0),
            setting(
                "Export",
                "Subscriptions, playlists, history and what you marked in one file, which everyone can \
                 read who gets it",
                button("Export", Message::Export),
            ),
            setting(
                "Import",
                "Adds to what is here. Nothing is replaced",
                button("Import", Message::Import),
            ),
            told,
            container(look::heading("Delete", 22.0)).padding(padding::top(14)),
            setting(
                "Everything Curiosa remembers",
                "History, playlists, subscriptions, and what you marked",
                button("Delete…", Message::Ask(true)),
            ),
            asking,
            text("Curiosa has no servers, and sends no statistics to anyone.")
                .style(text::secondary),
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
            self.problem = Some("The two passwords are different.".into());
            return Task::none();
        }
        self.saving = true;
        let password = self.typed.clone();
        let work = move || {
            if set {
                return lock::set(&library, &password);
            }
            if !lock::is_right(&library, &password) {
                return Err("That isn't the password.".into());
            }
            lock::remove(&library).map_err(|error| error.to_string())
        };
        Task::perform(blocking(work), |result| message(Message::LockChanged(result)))
    }

    fn view(&self, locked: bool) -> Element<'_> {
        let field = |label, words, id: &'static str, typed: fn(String) -> Message| {
            let field = text_input(label, words)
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
        let label = if locked { "Your password" } else { "New password" };
        let first = field(label, &self.typed, PASSWORD, Message::Password);
        let again = (!locked)
            .then(|| field("The same again", &self.again, "again", Message::PasswordAgain));
        let help = match &self.problem {
            Some(problem) => text(problem).style(text::warning),
            None if locked => text("Then Curiosa opens without a password."),
            None => text("Nobody can recover it if you forget it."),
        };
        let save = if locked { "Turn off the lock" } else { "Set password" };
        let ready = !self.saving && !self.typed.is_empty();
        let save = look::filled(save, look::BOLD)
            .style(look::primary)
            .on_press_maybe(ready.then_some(message(Message::SavePassword)));
        let cancel = look::words_button("Cancel").on_press(message(Message::EditLock(false)));
        let buttons = row![help.width(Fill), cancel, save].spacing(16).align_y(Center);
        let content = column![first, again, buttons].spacing(8);
        container(content.padding(12)).style(look::panel).into()
    }
}

/// Opens the page of a site, or goes back to all of them.
pub fn open(site: Option<String>) -> crate::Message {
    message(Message::Open(site))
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

/// The best quality to play, or `None` for the best that there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit(Option<u32>);

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(height) => write!(f, "{height}p"),
            None => f.write_str("Automatic"),
        }
    }
}

fn playback<'a>(width: f32, core: &Core) -> Element<'a> {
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
    let folder = look::filled("Change", look::MEDIUM)
        .style(look::secondary)
        .on_press(message(Message::AskFolder));
    let playback = column![
        look::heading("Playback", 22.0),
        setting(
            "Quality",
            "Automatic follows your connection where the site can do that",
            limit(settings.max_height, Message::MaxHeight),
        ),
        setting(
            "Previews",
            "Play a bit of a video without sound while the mouse is over it",
            switch(preview::is_on(core.library()), true, |on| message(Message::Previews(on))),
        ),
        setting(
            "Hide AI videos",
            "In every list, if the site says so or you marked them. Nothing is deleted",
            switch(settings.hide_ai, true, |on| message(Message::HideAi(on))),
        ),
        container(look::heading("Downloads", 22.0)).padding(padding::top(14)),
        setting("Folder", downloads::folder(core).display().to_string(), folder),
        setting(
            "Quality",
            "Automatic takes the best that there is",
            limit(settings.download_height, Message::DownloadHeight),
        ),
        setting("At the same time", "Downloads that run together", at_once),
    ];
    let keys = KEYS.iter().map(|(key, what)| {
        let key = container(text(*key).font(look::BOLD)).center_x(70).center_y(30);
        row![key.style(look::panel), text(*what)].spacing(16).align_y(Center).into()
    });
    let keys = column![look::heading("Keys", 22.0), column(keys).spacing(8)].spacing(12);
    columns(width, playback.into(), keys.into())
}

pub fn setting<'a>(
    title: impl text::IntoFragment<'a>,
    details: impl text::IntoFragment<'a>,
    control: impl Into<Element<'a>>,
) -> Element<'a> {
    let details = details.into_fragment();
    let details = (!details.is_empty()).then(|| text(details).style(text::secondary));
    let about = column![text(title).size(17).font(look::BOLD), details];
    row![about.width(Fill), control.into()].spacing(20).align_y(Center).padding([12, 0]).into()
}

/// A square switch, and what it does with its new state.
pub fn switch<'a>(on: bool, works: bool, change: impl Fn(bool) -> crate::Message) -> Element<'a> {
    let knob = container(space()).width(14).height(14).style(move |theme: &Theme| {
        let palette = theme.extended_palette();
        container::background(if on {
            palette.primary.base.text
        } else {
            palette.secondary.base.color
        })
    });
    let knob = container(knob).width(Fill).height(Fill).padding(5);
    let knob = if on { knob.align_right(Fill) } else { knob };
    let button = button(knob).width(44).height(24).padding(0).style(move |theme: &Theme, _| {
        let palette = theme.extended_palette();
        let style = button::Style::default();
        if on {
            return style.with_background(palette.primary.base.color);
        }
        let border =
            Border { color: palette.secondary.base.color, width: 2.0, ..border::rounded(0) };
        button::Style { border, ..style }
    });
    reach::button(button, works.then(|| change(!on)))
}

fn delete_all(library: &Library) -> Result<(), LibraryError> {
    library.clear_history()?;
    library.clear_ai_marks()?;
    library.clear_not_interested()?;
    for subscription in library.subscriptions()? {
        library.unsubscribe(&subscription.creator.site, &subscription.creator.item.id)?;
    }
    for playlist in library.playlists()? {
        if playlist.id != PlaylistId::WATCH_LATER {
            library.delete_playlist(playlist.id)?;
            continue;
        }
        while let rows = library.playlist(playlist.id, None)?.rows
            && !rows.is_empty()
        {
            for row in rows {
                let (site, id) = (&row.video.site, &row.video.item.id);
                library.remove_from_playlist(playlist.id, site, id)?;
            }
        }
    }
    Ok(())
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
        let export = library.export().map_err(|error| format!("The export failed. {error}"))?;
        write_private(file.path(), &export)
            .map_err(|error| format!("The file can't be written. {error}"))?;
        Ok("Exported.".into())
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
            .map_err(|error| format!("The file can't be read. {error}"))?;
        let added =
            library.import(&export).map_err(|error| format!("The import failed. {error}"))?;
        Ok(format!(
            "Imported: {} videos in the history, {} subscriptions and {} videos in playlists were \
             new.",
            added.history, added.subscriptions, added.playlist_videos
        ))
    };
    Some(blocking(work).await)
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Told<T> + Send + 'static) -> Told<T> {
    let result = tokio::task::spawn_blocking(work).await;
    result.unwrap_or_else(|_| Err("That failed because of a mistake in Curiosa.".into()))
}
