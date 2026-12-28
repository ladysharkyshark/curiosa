//! A list of videos: the start page, search results, or the videos of a creator.

use std::collections::HashMap;
use std::sync::Arc;

use curiosa_core::types::{Creator, CreatorItem, Error, HomeSection, Niche, VideoPage};
use curiosa_core::{
    CallError, Core, Feed, FeedState, Library, NewOfSubscriptions, PageRequest, Progress,
    SiteCreator, SiteNiche, SiteVideo, What, l10n,
};
use iced::widget::{button, column, container, row, sensor, space, text};
use iced::{Center, Color, Fill, Shrink, Task, Theme, task};

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, Message, Place, filters, niches, watch, words};

/// How wide the page has to be for two videos to carry on with.
const TWO_UNFINISHED: f32 = 720.0;
pub const AVATAR: f32 = 132.0;
const RECOMMENDED: What = What::Home(HomeSection::Recommended);
/// What the start page can show, in the order of its tabs.
fn sections() -> [(HomeSection, String); 3] {
    [
        (HomeSection::Recommended, l10n().recommended()),
        (HomeSection::Popular, l10n().popular()),
        (HomeSection::Newest, l10n().newest()),
    ]
}

/// A feed that is on a page of the app.
pub struct List {
    pub id: u64,
    pub scroll: f32,
    feed: Feed,
    /// The only site to search, if someone chose one.
    site: Option<String>,
    /// How many pages have arrived.
    pages: usize,
    /// By site. Loading stops when these are dropped.
    loading: HashMap<String, task::Handle>,
    /// Only on the start page.
    unfinished: Vec<(Arc<SiteVideo>, Progress)>,
    /// Only on the page of a creator.
    creator: Option<About>,
    /// Only on the page of a niche, with whether someone follows it.
    niche: Option<(SiteNiche, bool)>,
}

/// What is above the videos of a creator.
struct About {
    creator: SiteCreator,
    /// After it was loaded.
    details: Option<Creator>,
    subscribed: bool,
    /// Whether they count as AI.
    ai: bool,
}

impl List {
    /// Starts to load the first page of every site, or only of one.
    pub fn new(id: u64, what: What, site: Option<String>, core: &Core) -> (Self, Task<Message>) {
        let mut feed = core.feed(what.clone());
        if site.is_some() {
            feed = Feed::new(what.clone(), site.clone(), core.library().clone());
        }
        let mut list = Self {
            id,
            scroll: 0.0,
            feed,
            site,
            pages: 0,
            loading: HashMap::new(),
            unfinished: vec![],
            creator: None,
            niche: None,
        };
        list.refresh(core.library());
        let mut task = list.more(core);
        if let What::Niche { site, id: niche, name } = &what {
            let details = core.niche(site, niche.clone());
            let details = Task::perform(details, move |result| {
                Message::AboutNiche(id, result.map(Box::new).map_err(Arc::new))
            });
            list.niche = Some((niches::only_named(site, niche, name), false));
            list.refresh(core.library());
            task = Task::batch([task, details]);
        }
        if let What::Creator { site, id: creator, name } = what {
            let details = core.creator(&site, creator.clone());
            let details = Task::perform(details, move |result| {
                Message::About(id, result.map(Box::new).map_err(Arc::new))
            });
            let item = CreatorItem { id: creator, name, avatar: None, ai: false };
            let creator = SiteCreator { site, item };
            list.creator = Some(About { creator, details: None, subscribed: false, ai: false });
            list.refresh(core.library());
            task = Task::batch([task, details]);
        }
        (list, task)
    }

    pub fn what(&self) -> &What {
        self.feed.what()
    }

    pub fn site(&self) -> Option<&String> {
        self.site.as_ref()
    }

    /// Asks the library again, because other pages can change it.
    pub fn refresh(&mut self, library: &Library) {
        self.feed.refresh();
        if *self.what() == RECOMMENDED {
            let unfinished = watch::log_problem(library.unfinished(None));
            let unfinished = unfinished.into_iter().flat_map(|page| page.rows);
            let unfinished = unfinished.filter(|watched| !watched.gone).take(2);
            self.unfinished =
                unfinished.map(|watched| (Arc::new(watched.video), watched.progress)).collect();
        }
        if let Some(About { creator, subscribed, ai, .. }) = &mut self.creator {
            *ai = library.is_ai_creator(&creator.site, &creator.item);
            let now = library.is_subscribed(&creator.site, &creator.item.id);
            *subscribed = watch::log_problem(now).unwrap_or(false);
        }
        if let Some((niche, followed)) = &mut self.niche {
            let now = library.follows_niche(&niche.site, &niche.item.id);
            *followed = watch::log_problem(now).unwrap_or(false);
        }
    }

    /// Shows the videos too that were made with AI.
    pub fn show_ai(&mut self) {
        self.feed.show_ai();
    }

    /// Loads the next page of every site that has one.
    pub fn more(&mut self, core: &Core) -> Task<Message> {
        let requests = self.feed.more();
        self.load(requests, core)
    }

    /// Whether every site has answered, so that it can be loaded again.
    pub fn is_loaded(&self) -> bool {
        !self.feed.sites().any(|(_, state)| matches!(state, FeedState::Loading))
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

    /// Takes what a site says about the creator, and returns their picture's site and address.
    pub fn about(
        &mut self,
        result: Result<Box<Creator>, Arc<CallError>>,
        library: &Library,
    ) -> Option<(String, String)> {
        let about = self.creator.as_mut()?;
        match result {
            Ok(details) => {
                // The ID stays the one that the videos were found with.
                about.creator.item =
                    CreatorItem { id: about.creator.item.id.clone(), ..details.item.clone() };
                about.details = Some(*details);
            }
            // If it matters, loading the videos fails too.
            Err(error) => log::info!("{}", words::error(&about.creator.site, &error)),
        }
        // The site can have said that they are AI.
        self.refresh(library);
        let SiteCreator { site, item } = &self.creator.as_ref()?.creator;
        Some((site.clone(), item.avatar.clone()?))
    }

    /// Takes what a site says about the niche, and returns its picture's site and address.
    pub fn about_niche(
        &mut self,
        result: Result<Box<Niche>, Arc<CallError>>,
    ) -> Option<(String, String)> {
        let (niche, _) = self.niche.as_mut()?;
        match result {
            Ok(details) => niche.item = Niche { id: niche.item.id.clone(), ..*details },
            // If it matters, loading the videos fails too.
            Err(error) => log::info!("{}", words::error(&niche.site, &error)),
        }
        Some((niche.site.clone(), niche.item.picture.clone()?))
    }

    /// The niche, and whether someone follows it.
    pub fn niche(&self) -> Option<&(SiteNiche, bool)> {
        self.niche.as_ref()
    }

    /// The creator, and whether someone follows them.
    pub fn creator(&self) -> Option<(&SiteCreator, bool)> {
        self.creator.as_ref().map(|about| (&about.creator, about.subscribed))
    }

    /// Remembers that a card was visible.
    pub fn shown(&mut self, card: &Arc<SiteVideo>) {
        self.feed.shown(card);
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        core: &'a Core,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        // Problems with a first page are at the top, and later ones where the page would be.
        let failed = |first| {
            self.feed.sites().filter_map(move |(site, state)| match state {
                FeedState::Failed(error) if first && self.wants_login(error) => {
                    let log_in = filters::link(l10n().log_in(), Message::LogIn(site.to_owned()));
                    let words = words::recommends_with_login(name(names, site));
                    // It says so for all of them.
                    (!self.only_with_login()).then(|| look::notice(&words, Some(log_in)))
                }
                FeedState::Failed(error) if self.feed.failed_first(site) == first => {
                    let retry = Message::Retry(self.id, site.to_owned());
                    let retry = filters::link(l10n().try_again(), retry);
                    Some(look::notice(&words::error(name(names, site), error), Some(retry)))
                }
                _ => None,
            })
        };
        let hidden = self.feed.hidden();
        let note = words::hidden_ai(hidden).filter(|_| !self.feed.hides_creator()).map(|words| {
            let show = filters::link(l10n().show_hidden(), Message::ShowAi(self.id));
            row![text(words).style(text::secondary), show].spacing(8).align_y(Center)
        });
        let footer: Element<'_> = if self.feed.hides_creator() {
            let show = filters::link(l10n().show_hidden(), Message::ShowAi(self.id));
            look::notice(&l10n().hidden_ai_creator(), Some(show))
        } else {
            let end = text(words::feed_end(core, &self.feed));
            if self.feed.waits() {
                sensor(end)
                    .key(self.pages)
                    .anticipate(1000)
                    .on_show(|_| Message::More(self.id))
                    .into()
            } else if self.is_loaded() && !self.feed.videos().is_empty() {
                end.style(text::secondary).into()
            } else {
                end.into()
            }
        };
        let top: Option<Element<'_>> = match self.what() {
            What::Home(section) => Some(self.home(*section, width, names, pictures)),
            What::Favourites => Some(
                container(look::heading(l10n().favorites(), 30.0))
                    .padding(iced::padding::top(18))
                    .into(),
            ),
            What::Search(search) => {
                let missing: Vec<_> = self
                    .feed
                    .sites()
                    .filter_map(|(id, _)| Some((id, search.missing(core.site(id)?.info()))))
                    .collect();
                Some(filters::view(search, self.site.as_ref(), names, &missing, width))
            }
            // They have a page of their own.
            What::Shorts => None,
            What::Creator { .. } => self.creator.as_ref().map(|about| {
                about.view(names, pictures, !core.library().incognito(), self.is_loaded())
            }),
            What::Niche { .. } => self.niche.as_ref().map(|(niche, followed)| {
                let keeps = !core.library().incognito();
                niches::about(niche, *followed, keeps, self.is_loaded(), names, pictures)
            }),
        };
        // Without anything in them, they would still have space around them.
        let failures = |first| {
            let mut failed = failed(first).peekable();
            failed.peek().is_some().then(|| column(failed).spacing(8))
        };
        let (above, below) = (failures(true), failures(false));
        column![
            top,
            above,
            note,
            card::grid(self.feed.videos(), width, names, pictures),
            below,
            container(footer).center_x(Fill).padding(20),
        ]
        .spacing(16)
        .into()
    }

    /// Whether a site only has this list for someone who is logged in.
    fn wants_login(&self, error: &CallError) -> bool {
        *self.what() == RECOMMENDED && matches!(error, CallError::Site(Error::LoginRequired))
    }

    /// Whether that is so for every site.
    fn only_with_login(&self) -> bool {
        self.feed.sites().next().is_some()
            && self.feed.sites().all(|(_, state)| match state {
                FeedState::Failed(error) => self.wants_login(error),
                _ => false,
            })
    }

    /// What is above the videos of the start page.
    fn home<'a>(
        &'a self,
        shown: HomeSection,
        width: f32,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let tabs =
            sections().map(|(section, words)| tab(words, Message::Home(section), section == shown));
        let more = match shown {
            HomeSection::Recommended if self.only_with_login() => Some(self.log_in(names)),
            HomeSection::Recommended => self.carry_on(width, pictures),
            HomeSection::Popular => None,
            HomeSection::Newest => {
                let NewOfSubscriptions { s0, subscriptions_link, s1 } =
                    l10n().new_of_subscriptions();
                let link = filters::link(subscriptions_link, Message::Go(Place::Subscriptions));
                let around = |words: String| text(words.trim().to_owned()).style(text::secondary);
                let words = row![around(s0), link, around(s1)];
                Some(words.spacing(5).align_y(Center).wrap().into())
            }
        };
        column![row(tabs).spacing(32), more].spacing(16).into()
    }

    /// Instead of recommendations, if no site has any without a login.
    fn log_in<'a>(&'a self, names: &'a Names) -> Element<'a> {
        let why = l10n().no_recommendations();
        let (title, why) = words::split(&why);
        let sites = self.feed.sites().map(|(site, _)| {
            let words = l10n().log_in_to(name(names, site));
            let log_in = look::filled(words, look::BOLD).style(look::primary);
            log_in.on_press(Message::LogIn(site.to_owned())).into()
        });
        let popular = look::filled(l10n().see_popular(), look::MEDIUM)
            .style(look::secondary)
            .on_press(Message::Home(HomeSection::Popular));
        let buttons = row(sites).push(popular).spacing(12).wrap().vertical_spacing(12);
        let words = column![look::heading(title.to_owned(), 22.0), text(why.to_owned())]
            .spacing(8)
            .max_width(560);
        column![words, buttons].spacing(18).padding(iced::padding::top(12)).into()
    }

    /// The videos that someone did not finish.
    fn carry_on<'a>(&'a self, width: f32, pictures: &'a Pictures) -> Option<Element<'a>> {
        if self.unfinished.is_empty() {
            return None;
        }
        let count = if width < TWO_UNFINISHED { 1 } else { 2 };
        let cards = self.unfinished.iter().take(count);
        let cards = cards.map(|(card, progress)| card::unfinished(card, *progress, pictures));
        let title = look::heading(l10n().continue_watching(), 26.0);
        let cards = container(row(cards).spacing(20)).padding(iced::padding::bottom(8));
        Some(column![title, cards].spacing(12).into())
    }
}

/// The name of a list on the start page, with a line below the one that is visible.
/// A big word that chooses what a page shows.
pub fn tab<'a>(words: String, message: Message, shown: bool) -> Element<'a> {
    let line = container(space()).width(Fill).height(4);
    let line = line.style(move |theme: &Theme| {
        let line = if shown { theme.palette().primary } else { Color::TRANSPARENT };
        container::background(line)
    });
    let content = column![look::heading(words, 26.0), line].spacing(8).width(Shrink);
    button(content)
        .padding(iced::padding::top(8))
        .style(move |theme: &Theme, status| {
            let text_color = match status {
                _ if shown => theme.palette().primary,
                button::Status::Hovered | button::Status::Pressed => theme.palette().text,
                _ => theme.extended_palette().secondary.base.color,
            };
            button::Style { text_color, ..Default::default() }
        })
        .on_press(message)
        .into()
}

impl About {
    fn view<'a>(
        &'a self,
        names: &'a Names,
        pictures: &'a Pictures,
        keeps: bool,
        loaded: bool,
    ) -> Element<'a> {
        let item = &self.creator.item;
        let details = self.details.as_ref();
        let (videos, subscribers) =
            details.map_or((None, None), |details| (details.videos, details.subscribers));
        let facts = words::about_creator(name(names, &self.creator.site), videos, subscribers);
        let description = details.and_then(|details| details.description.as_deref());
        let description = description.map(|words| text(words).width(Fill));
        let copy = details.map(|details| {
            look::action(Icon::Link, l10n().copy_link())
                .on_press(Message::Copy(details.url.clone()))
        });
        let refresh = look::action(Icon::Refresh, l10n().load_again())
            .on_press_maybe(loaded.then_some(Message::Refresh));
        let subscribe = subscribe(&self.creator, self.subscribed, keeps);
        let words = if self.ai { l10n().not_ai() } else { l10n().mark_ai() };
        let mark = Message::MarkAiCreator(self.creator.clone(), !self.ai);
        let mark = look::words_button(words).on_press_maybe(keeps.then_some(mark));
        let actions = row![subscribe, copy, refresh, mark].spacing(14);
        let about = column![
            look::heading(&item.name, 38.0),
            text(facts).style(text::secondary),
            description,
            container(actions).padding(iced::padding::top(6)),
        ];
        let picture = item.avatar.as_deref();
        let picture = picture.map(|url| card::picture(Some(url), AVATAR, AVATAR, pictures));
        let head = row![picture, about.spacing(4).width(Fill)].spacing(22).align_y(Center);
        column![head, look::heading(l10n().videos(), 22.0)]
            .spacing(22)
            .padding(iced::padding::top(24))
            .into()
    }
}

/// `keeps` says whether the library takes new subscriptions.
pub fn subscribe<'a>(creator: &SiteCreator, subscribed: bool, keeps: bool) -> look::Button<'a> {
    let (words, font) = if subscribed {
        (l10n().subscribed(), look::MEDIUM)
    } else {
        (l10n().subscribe(), look::BOLD)
    };
    look::filled(words, font)
        .style(if subscribed { look::secondary } else { look::primary })
        .on_press_maybe(
            (keeps || subscribed).then(|| Message::Subscribe(creator.clone(), !subscribed)),
        )
}

pub fn name<'a>(names: &'a Names, site: &'a str) -> &'a str {
    names.get(site).map_or(site, String::as_str)
}
