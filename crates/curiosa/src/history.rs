//! The page with everything that was watched.

use std::sync::Arc;

use curiosa_core::types::Timestamp;
use curiosa_core::{Cursor, HidingList, Library, Progress, SiteVideo, Watched, l10n};
use iced::widget::{column, container, row, sensor, space, text, text_input};
use iced::{Center, Fill, padding};

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, list, watch, words};

#[derive(Debug, Clone)]
pub enum Message {
    /// Shows the shorts, or the other videos.
    Shorts(bool),
    Words(String),
    More,
    /// The site and ID of a video.
    Remove(String, String),
    /// Asks before everything is deleted, or stops asking.
    Ask(bool),
    DeleteAll,
    Pause(bool),
}

#[derive(Default)]
pub struct History {
    pub scroll: f32,
    /// Whether it shows the shorts, which have a history of their own.
    shorts: bool,
    words: String,
    rows: Vec<Row>,
    next: Option<Cursor>,
    /// How many videos are hidden, because they were made with AI.
    hidden: u32,
    asking: bool,
    paused: bool,
}

struct Row {
    card: Arc<SiteVideo>,
    at: Timestamp,
    progress: Progress,
    gone: bool,
}

impl From<Watched> for Row {
    fn from(watched: Watched) -> Self {
        let Watched { video, at, progress, gone } = watched;
        Self { card: Arc::new(video), at, progress, gone }
    }
}

impl History {
    /// Reads it again, at least as much as there was.
    pub fn refresh(&mut self, library: &Library) {
        let count = self.rows.len();
        self.paused = library.settings().history_paused;
        self.rows.clear();
        self.next = None;
        self.hidden = watch::log_problem(library.hidden_in(if self.shorts {
            HidingList::ShortsHistory
        } else {
            HidingList::History
        }))
        .unwrap_or(0);
        self.load(library);
        while self.rows.len() < count && self.next.is_some() {
            self.load(library);
        }
    }

    fn load(&mut self, library: &Library) {
        let cursor = self.next.take();
        let page = if self.shorts {
            library.shorts_history(&self.words, cursor)
        } else {
            library.history(&self.words, cursor)
        };
        if let Some(page) = watch::log_problem(page) {
            self.rows.extend(page.rows.into_iter().map(Row::from));
            self.next = page.next;
        }
    }

    pub fn update(&mut self, message: Message, library: &Library) {
        match message {
            Message::Shorts(shorts) => {
                *self = Self { shorts, ..Self::default() };
                self.refresh(library);
            }
            Message::Words(words) => {
                self.words = words;
                self.rows.clear();
                self.refresh(library);
            }
            Message::More if self.next.is_some() => self.load(library),
            Message::More => {}
            Message::Remove(site, id) => {
                watch::log_problem(library.forget(&site, &id));
                self.refresh(library);
            }
            Message::Ask(asking) => self.asking = asking,
            Message::DeleteAll => {
                self.asking = false;
                watch::log_problem(if self.shorts {
                    library.clear_shorts_history()
                } else {
                    library.clear_history()
                });
                self.refresh(library);
            }
            Message::Pause(paused) => {
                let change = library.change_settings(|settings| settings.history_paused = paused);
                watch::log_problem(change);
                self.paused = library.settings().history_paused;
            }
        }
    }

    pub fn view<'a>(&'a self, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        let button = |words: String, message| {
            look::filled(words, look::MEDIUM)
                .style(look::secondary)
                .on_press(crate::Message::History(message))
        };
        let pause = if self.paused { l10n().continue_history() } else { l10n().pause_history() };
        let head = row![
            container(look::heading(l10n().history(), 30.0)).width(Fill),
            button(pause, Message::Pause(!self.paused)),
            button(l10n().delete_ask(), Message::Ask(true)),
        ];
        let head = head.spacing(16).align_y(Center);
        let asking = self.asking.then(|| {
            let (question, delete) = if self.shorts {
                (l10n().delete_shorts_history_question(), l10n().delete_shorts_history())
            } else {
                (l10n().delete_history_question(), l10n().delete_history())
            };
            look::question(
                &question,
                delete,
                crate::Message::History(Message::DeleteAll),
                crate::Message::History(Message::Ask(false)),
            )
        });
        let tab = |words, shorts| {
            let message = crate::Message::History(Message::Shorts(shorts));
            list::tab(words, message, self.shorts == shorts)
        };
        let tabs = row![tab(l10n().videos(), false), tab(l10n().shorts(), true)].spacing(32);
        let paused = self.paused.then(|| look::notice(&l10n().history_paused(), None));
        let field = text_input(&l10n().search_history(), &self.words)
            .on_input(|words| crate::Message::History(Message::Words(words)))
            .size(17)
            .padding(0)
            .style(look::field);
        let field = look::with_icon(Icon::Search, field);

        let mut before = None;
        let rows = self.rows.iter().flat_map(|row| {
            let day = words::day(row.at);
            let title = (before.as_ref() != Some(&day))
                .then(|| container(look::heading(day.clone(), 22.0)).padding(padding::top(18)));
            before = Some(day);
            title.map(Element::from).into_iter().chain([row.view(self.shorts, names, pictures)])
        });
        let more = self.next.is_some().then(|| {
            sensor(space().height(1))
                .key(self.rows.len())
                .anticipate(1000)
                .on_show(|_| crate::Message::History(Message::More))
        });
        let hidden = look::hidden_ai(self.hidden);
        let empty = (self.rows.is_empty() && hidden.is_none()).then(|| {
            let words = if self.words.is_empty() && self.shorts {
                l10n().shorts_history_empty()
            } else if self.words.is_empty() {
                l10n().history_empty()
            } else {
                l10n().history_nothing_found()
            };
            container(text(words).style(text::secondary)).padding(padding::top(18))
        });
        column![head, tabs, asking, paused, field, hidden]
            .extend(rows)
            .push(empty)
            .push(more)
            .spacing(12)
            .padding(padding::vertical(18))
            .into()
    }
}

impl Row {
    fn view<'a>(&'a self, short: bool, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        let item = &self.card.item;
        let (part, state) = words::watched(item, &self.progress);
        // All shorts are here because someone saw their end.
        let open = if short { crate::Message::OpenShort } else { crate::Message::Open };
        let bar = container(look::progress(part)).max_width(300).padding(padding::top(6));
        let video =
            card::line(&self.card, self.gone, (!short).then(|| bar.into()), open, names, pictures);
        let remove = Message::Remove(self.card.site.clone(), item.id.clone());
        let remove = look::words_button(l10n().remove()).on_press(crate::Message::History(remove));
        row![video, (!short).then(|| text(state)), remove].spacing(16).align_y(Center).into()
    }
}
