//! The page with everything that was watched.

use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::Timestamp;
use curiosa_core::{Cursor, HidingList, Library, Progress, SiteVideo, Watched};
use iced::widget::{column, container, row, sensor, space, text, text_input};
use iced::{Center, Fill, padding};
use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, watch, words};

#[derive(Debug, Clone)]
pub enum Message {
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
        self.hidden = watch::log_problem(library.hidden_in(HidingList::History)).unwrap_or(0);
        self.load(library);
        while self.rows.len() < count && self.next.is_some() {
            self.load(library);
        }
    }

    fn load(&mut self, library: &Library) {
        let page = library.history(&self.words, self.next.take());
        if let Some(page) = watch::log_problem(page) {
            self.rows.extend(page.rows.into_iter().map(Row::from));
            self.next = page.next;
        }
    }

    pub fn update(&mut self, message: Message, library: &Library) {
        match message {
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
                watch::log_problem(library.clear_history());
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
        let button = |words, message| {
            look::filled(words, look::MEDIUM)
                .style(look::secondary)
                .on_press(crate::Message::History(message))
        };
        let pause = if self.paused { "Continue history" } else { "Pause history" };
        let head = row![
            container(look::heading("History", 30.0)).width(Fill),
            button(pause, Message::Pause(!self.paused)),
            button("Delete…", Message::Ask(true)),
        ];
        let head = head.spacing(16).align_y(Center);
        let asking = self.asking.then(|| {
            let words = "Delete the whole history? You can't undo that. Subscriptions and \
                         playlists stay.";
            look::question(
                words,
                "Delete history",
                crate::Message::History(Message::DeleteAll),
                crate::Message::History(Message::Ask(false)),
            )
        });
        let paused = self.paused.then(|| {
            look::notice("The history is paused. What you watch now is not added to it.", None)
        });
        let field = text_input("Search your history", &self.words)
            .on_input(|words| crate::Message::History(Message::Words(words)))
            .size(17)
            .padding(0)
            .style(look::field);
        let field = look::with_icon(Icon::Search, field);

        let today = ZonedDateTime::now().date();
        let mut before = None;
        let rows = self.rows.iter().flat_map(|row| {
            let day = day(row.at);
            let title = (before != Some(day)).then(|| {
                container(look::heading(day_words(day, today), 22.0)).padding(padding::top(18))
            });
            before = Some(day);
            title.map(Element::from).into_iter().chain([row.view(names, pictures)])
        });
        let more = self.next.is_some().then(|| {
            sensor(space().height(1))
                .key(self.rows.len())
                .anticipate(1000)
                .on_show(|_| crate::Message::History(Message::More))
        });
        let hidden = look::hidden_ai(self.hidden);
        let empty = (self.rows.is_empty() && hidden.is_none()).then(|| {
            let words = if self.words.is_empty() {
                "Videos that you watch appear here."
            } else {
                "Nothing in your history has these words."
            };
            container(text(words).style(text::secondary)).padding(padding::top(18))
        });
        column![head, asking, paused, field, hidden]
            .extend(rows)
            .push(empty)
            .push(more)
            .spacing(12)
            .padding(padding::vertical(18))
            .into()
    }
}

impl Row {
    fn view<'a>(&'a self, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        let item = &self.card.item;
        let length = item.duration.map(|seconds| Duration::from_secs(u64::from(seconds)));
        let position = self.progress.position;
        let (part, state) = match length {
            _ if self.progress.finished => (1.0, "Watched".into()),
            Some(length) => (
                position.as_secs_f32() / length.as_secs_f32().max(1.0),
                format!("{} of {}", words::time(position), words::time(length)),
            ),
            None => (0.0, words::time(position)),
        };
        let bar = container(look::progress(part)).max_width(300).padding(padding::top(6));
        let video = card::line(&self.card, self.gone, Some(bar.into()), names, pictures);
        let remove = Message::Remove(self.card.site.clone(), item.id.clone());
        let remove = look::words_button("Remove").on_press(crate::Message::History(remove));
        row![video, text(state), remove].spacing(16).align_y(Center).into()
    }
}

fn day(at: Timestamp) -> Date {
    let at = i64::try_from(at).ok().and_then(|at| jiff::Timestamp::from_second(at).ok());
    at.unwrap_or_default().to_zoned_datetime(TimeZone::system()).date()
}

/// How one would call a day.
fn day_words(day: Date, today: Date) -> String {
    let age = day.until(today).map_or(0, |span| span.get_days());
    match age {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.strftime("%A").to_string(),
        _ if day.year() == today.year() => day.strftime("%-d %B").to_string(),
        _ => day.strftime("%-d %B %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn days_have_names() {
        let today = date(2026, 12, 26);
        let words = |year, month, day| day_words(date(year, month, day), today);
        assert_eq!(words(2026, 12, 26), "Today");
        // The clock was wrong.
        assert_eq!(words(2026, 12, 27), "Today");
        assert_eq!(words(2026, 12, 25), "Yesterday");
        assert_eq!(words(2026, 12, 24), "Thursday");
        assert_eq!(words(2026, 12, 19), "19 December");
        assert_eq!(words(2025, 12, 26), "26 December 2025");
    }
}
