//! A list of videos: the start page, search results, or the videos of a creator.

use std::collections::HashSet;
use std::sync::Arc;

use curiosa_core::CallError;
use curiosa_core::types::VideoPage;
use iced::widget::{button, column, container, row, sensor, text};
use iced::{Center, Fill, Task, task};

use crate::card::{self, Card};
use crate::pictures::Pictures;
use crate::source::Source;
use crate::{Element, Message, words};

/// What a list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// What the sites show first.
    Home,
    /// What the sites find for these words.
    Search(String),
    /// The videos of a creator, who is on one site.
    Creator { site: String, id: String, name: String },
}

/// Pages of all sites, mixed into one list.
pub struct List {
    pub id: u64,
    pub what: What,
    sites: Vec<Site>,
    cards: Vec<Arc<Card>>,
    /// Sites repeat videos when new ones push them to the next page.
    known: HashSet<(String, String)>,
    /// Where the pages that were loaded last begin.
    round: usize,
    /// How many cards have been visible.
    seen: usize,
    /// How many pages have arrived.
    pages: usize,
    pub scroll: f32,
}

struct Site {
    id: String,
    name: String,
    /// Of the page that comes next, or that is loading or failed.
    cursor: Option<String>,
    state: State,
}

enum State {
    /// Loading stops when this is dropped.
    Loading(#[allow(dead_code, reason = "it is only dropped")] task::Handle),
    /// There is another page.
    More,
    End,
    Failed(Arc<CallError>),
}

impl List {
    /// Starts to load the first page of every site.
    pub fn new(id: u64, what: What, source: &dyn Source) -> (Self, Task<Message>) {
        let mut sites = source.sites();
        if let What::Creator { site, .. } = &what {
            sites.retain(|(id, _)| id == site);
        }
        let site = |(id, name)| Site { id, name, cursor: None, state: State::More };
        let mut list = Self {
            id,
            what,
            sites: sites.into_iter().map(site).collect(),
            cards: vec![],
            known: HashSet::new(),
            round: 0,
            seen: 0,
            pages: 0,
            scroll: 0.0,
        };
        let task = list.more(source);
        (list, task)
    }

    /// Loads the next page of every site that has one.
    pub fn more(&mut self, source: &dyn Source) -> Task<Message> {
        self.round = self.cards.len();
        let ready = self.sites.iter_mut().filter(|site| matches!(site.state, State::More));
        Task::batch(ready.map(|site| site.load(self.id, &self.what, source)))
    }

    /// Tries a site again that failed.
    pub fn retry(&mut self, site: &str, source: &dyn Source) -> Task<Message> {
        match self.sites.iter_mut().find(|other| other.id == site) {
            Some(site) => site.load(self.id, &self.what, source),
            None => Task::none(),
        }
    }

    /// Takes the result of [`Site::load`].
    pub fn loaded(&mut self, site: &str, result: Result<VideoPage, Arc<CallError>>) {
        let Some(site) = self.sites.iter_mut().find(|other| other.id == site) else { return };
        self.pages += 1;
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                log::info!("{}: {}", site.id, words::error(&site.name, &error));
                site.state = State::Failed(error);
                return;
            }
        };
        let known = &mut self.known;
        let new: Vec<_> = page
            .items
            .into_iter()
            .filter(|item| known.insert((site.id.clone(), item.id.clone())))
            .map(|item| {
                Arc::new(Card { site: site.id.clone(), site_name: site.name.clone(), item })
            })
            .collect();
        log::info!("{}: page with {} new videos", site.id, new.len());
        // Without new videos, asking for more could go on forever.
        site.state = if page.next.is_some() && !new.is_empty() { State::More } else { State::End };
        site.cursor = page.next;

        // Nothing moves that was visible, except at the very start, where the fastest site would
        // otherwise have the top for itself.
        let start = if self.scroll == 0.0 { self.round } else { self.round.max(self.seen) };
        let others = self.cards.split_off(start.min(self.cards.len()));
        self.cards.extend(mix(others, new));
    }

    /// Remembers that a card was visible.
    pub fn shown(&mut self, card: &Arc<Card>) {
        if let Some(index) = self.cards.iter().position(|other| Arc::ptr_eq(other, card)) {
            self.seen = self.seen.max(index + 1);
        }
    }

    pub fn view<'a>(&'a self, width: f32, pictures: &'a Pictures) -> Element<'a> {
        // Problems with a first page are at the top, and later ones where the page would be.
        let failed = |first| {
            self.sites.iter().filter_map(move |site| match &site.state {
                State::Failed(error) if site.cursor.is_none() == first => {
                    Some(self.failure(site, error))
                }
                _ => None,
            })
        };
        let any = |test: fn(&State) -> bool| self.sites.iter().any(|site| test(&site.state));
        let footer: Element<'_> = if self.sites.is_empty() {
            text("There are no plugins, so there are no sites to show.").into()
        } else if any(|state| matches!(state, State::Loading(_))) {
            let loading = self.sites.iter().filter(|site| matches!(site.state, State::Loading(_)));
            let names: Vec<_> = loading.map(|site| site.name.as_str()).collect();
            text(format!("Loading {}…", names.join(" and "))).into()
        } else if any(|state| matches!(state, State::More)) {
            sensor(text("Loading…"))
                .key(self.pages)
                .anticipate(1000)
                .on_show(|_| Message::More(self.id))
                .into()
        } else if !self.cards.is_empty() {
            text("That's everything.").style(text::secondary).into()
        } else if any(|state| matches!(state, State::End)) {
            text("Nothing found.").into()
        } else {
            text("").into()
        };
        let title = match &self.what {
            What::Creator { name, .. } => Some(text(name).size(22)),
            _ => None,
        };
        column![
            title,
            column(failed(true)).spacing(8),
            card::grid(&self.cards, width, pictures),
            column(failed(false)).spacing(8),
            container(footer).center_x(Fill).padding(20),
        ]
        .spacing(16)
        .into()
    }

    fn failure<'a>(&self, site: &'a Site, error: &CallError) -> Element<'a> {
        let words = text(words::error(&site.name, error)).width(Fill);
        let retry = Message::Retry(self.id, site.id.clone());
        let retry = button("Try again").on_press(retry).style(button::secondary);
        container(row![words, retry].spacing(10).align_y(Center))
            .padding(10)
            .width(Fill)
            .style(container::bordered_box)
            .into()
    }
}

impl Site {
    fn load(&mut self, list: u64, what: &What, source: &dyn Source) -> Task<Message> {
        let page = match what {
            What::Home => source.home(&self.id, self.cursor.clone()),
            What::Search(words) => source.search(&self.id, words, self.cursor.clone()),
            What::Creator { id, .. } => source.creator(&self.id, id, self.cursor.clone()),
        };
        let id = self.id.clone();
        let task = Task::perform(page, move |result| {
            Message::Page(list, id.clone(), result.map_err(Arc::new))
        });
        let (task, handle) = task.abortable();
        self.state = State::Loading(handle.abort_on_drop());
        task
    }
}

/// Spreads the cards of another site evenly among the cards that are there.
fn mix(cards: Vec<Arc<Card>>, new: Vec<Arc<Card>>) -> Vec<Arc<Card>> {
    let sites: HashSet<_> = cards.iter().map(|card| card.site.clone()).collect();
    let mut mixed = Vec::with_capacity(cards.len() + new.len());
    let (mut cards, mut new) = (cards.into_iter(), new.into_iter());
    loop {
        let before = mixed.len();
        mixed.extend(cards.by_ref().take(sites.len()));
        mixed.extend(new.next());
        if mixed.len() == before {
            return mixed;
        }
    }
}

#[cfg(test)]
mod tests {
    use curiosa_core::types::VideoItem;

    use super::*;

    fn cards(site: &str, count: usize) -> Vec<Arc<Card>> {
        let item = |index: usize| VideoItem {
            id: index.to_string(),
            title: String::new(),
            thumbnail: None,
            preview: None,
            duration: None,
            height: None,
            views: None,
            rating: None,
            uploaded: None,
            creator: None,
        };
        let card = |index| Card { site: site.into(), site_name: site.into(), item: item(index) };
        (0..count).map(card).map(Arc::new).collect()
    }

    fn order(cards: &[Arc<Card>]) -> String {
        cards.iter().map(|card| card.site.as_str()).collect()
    }

    #[test]
    fn sites_take_turns() {
        let two = mix(cards("a", 3), cards("b", 5));
        assert_eq!(order(&two), "abababbb");
        assert_eq!(order(&mix(mix(cards("a", 2), cards("b", 2)), cards("c", 2))), "abcabc");
        assert_eq!(order(&mix(vec![], cards("a", 2))), "aa");
        assert_eq!(order(&mix(cards("a", 2), vec![])), "aa");
    }
}
