//! A list of videos: the start page, search results, or the videos of a creator.

use std::collections::HashMap;
use std::sync::Arc;

use curiosa_core::types::VideoPage;
use curiosa_core::{CallError, Core, Feed, FeedState, PageRequest, SiteVideo, What};
use iced::widget::{button, column, container, row, sensor, text};
use iced::{Center, Fill, Task, task};

use crate::card::{self, Names};
use crate::pictures::Pictures;
use crate::{Element, Message, words};

/// A feed that is on a page of the app.
pub struct List {
    pub id: u64,
    pub scroll: f32,
    feed: Feed,
    /// How many pages have arrived.
    pages: usize,
    /// By site. Loading stops when these are dropped.
    loading: HashMap<String, task::Handle>,
}

impl List {
    /// Starts to load the first page of every site.
    pub fn new(id: u64, what: What, core: &Core) -> (Self, Task<Message>) {
        let feed = core.feed(what);
        let mut list = Self { id, scroll: 0.0, feed, pages: 0, loading: HashMap::new() };
        let task = list.more(core);
        (list, task)
    }

    pub fn what(&self) -> &What {
        self.feed.what()
    }

    /// Loads the next page of every site that has one.
    pub fn more(&mut self, core: &Core) -> Task<Message> {
        let requests = self.feed.more();
        self.load(requests, core)
    }

    /// Tries a site again that failed.
    pub fn retry(&mut self, site: &str, core: &Core) -> Task<Message> {
        let request = self.feed.retry(site);
        self.load(request, core)
    }

    fn load(
        &mut self,
        requests: impl IntoIterator<Item = PageRequest>,
        core: &Core,
    ) -> Task<Message> {
        let id = self.id;
        let tasks = requests.into_iter().map(|request| {
            let site = request.site.clone();
            let loading = site.clone();
            let page = core.page(self.feed.what(), request);
            let task = Task::perform(page, move |result| {
                Message::Page(id, site.clone(), result.map_err(Arc::new))
            });
            let (task, handle) = task.abortable();
            self.loading.insert(loading, handle.abort_on_drop());
            task
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    /// Takes the result of [`Self::load`].
    pub fn loaded(&mut self, site: &str, result: Result<VideoPage, Arc<CallError>>) {
        self.pages += 1;
        match &result {
            Ok(page) => log::info!("{site}: page with {} videos", page.items.len()),
            Err(error) => log::info!("{site}: {}", words::error(site, error)),
        }
        self.feed.loaded(site, result, self.scroll == 0.0);
    }

    /// Remembers that a card was visible.
    pub fn shown(&mut self, card: &Arc<SiteVideo>) {
        self.feed.shown(card);
    }

    pub fn view<'a>(&'a self, width: f32, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        // Problems with a first page are at the top, and later ones where the page would be.
        let failed = |first| {
            self.feed.sites().filter_map(move |(site, state)| match state {
                FeedState::Failed(error) if self.feed.failed_first(site) == first => {
                    Some(self.failure(site, name(names, site), error))
                }
                _ => None,
            })
        };
        let any = |test: fn(&FeedState) -> bool| self.feed.sites().any(|(_, state)| test(state));
        let footer: Element<'_> = if self.feed.sites().next().is_none() {
            text("There are no plugins, so there are no sites to show.").into()
        } else if any(|state| matches!(state, FeedState::Loading)) {
            let loading =
                self.feed.sites().filter(|(_, state)| matches!(state, FeedState::Loading));
            let names: Vec<_> = loading.map(|(site, _)| name(names, site)).collect();
            text(format!("Loading {}…", names.join(" and "))).into()
        } else if any(|state| matches!(state, FeedState::More)) {
            sensor(text("Loading…"))
                .key(self.pages)
                .anticipate(1000)
                .on_show(|_| Message::More(self.id))
                .into()
        } else if !self.feed.videos().is_empty() {
            text("That's everything.").style(text::secondary).into()
        } else if any(|state| matches!(state, FeedState::End)) {
            text("Nothing found.").into()
        } else {
            text("").into()
        };
        let title = match self.what() {
            What::Creator { name, .. } => Some(text(name).size(22)),
            _ => None,
        };
        column![
            title,
            column(failed(true)).spacing(8),
            card::grid(self.feed.videos(), width, names, pictures),
            column(failed(false)).spacing(8),
            container(footer).center_x(Fill).padding(20),
        ]
        .spacing(16)
        .into()
    }

    fn failure<'a>(&self, site: &str, name: &str, error: &CallError) -> Element<'a> {
        let words = text(words::error(name, error)).width(Fill);
        let retry = Message::Retry(self.id, site.to_owned());
        let retry = button("Try again").on_press(retry).style(button::secondary);
        container(row![words, retry].spacing(10).align_y(Center))
            .padding(10)
            .width(Fill)
            .style(container::bordered_box)
            .into()
    }
}

fn name<'a>(names: &'a Names, site: &'a str) -> &'a str {
    names.get(site).map_or(site, String::as_str)
}
