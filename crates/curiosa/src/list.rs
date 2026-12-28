//! A list of videos: the start page, search results, or the videos of a creator.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use curiosa_core::types::{Creator, CreatorItem, HomeSection, VideoPage};
use curiosa_core::{
    CallError, Core, Feed, FeedState, HomeTab, Library, LibraryError, PageRequest, Progress,
    Recommended, SiteCreator, SiteVideo, What,
};
use iced::widget::{button, column, container, row, sensor, space, text};
use iced::{Center, Color, Fill, Shrink, Task, Theme, task};

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, Message, Place, filters, watch, words};

/// How wide the page has to be for two videos to carry on with.
const TWO_UNFINISHED: f32 = 720.0;
const AVATAR: f32 = 132.0;
/// Of the words below a card.
const SMALL: f32 = 15.0;
/// What the start page can show.
const TABS: [(HomeTab, &str); 3] = [
    (HomeTab::Recommended, "Recommended"),
    (HomeTab::Popular, "Popular"),
    (HomeTab::Newest, "New"),
];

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
    /// Only for [`What::Recommended`]: while the list is made, and why that failed.
    making: Option<task::Handle>,
    problem: Option<Arc<LibraryError>>,
    /// The sites that it couldn't ask.
    missing: Vec<(String, Arc<CallError>)>,
    /// Whether it is the same for everyone.
    few: bool,
    /// Those that someone isn't interested in, which stay until the list is loaded again.
    not_interested: HashSet<(String, String)>,
    /// The recommended videos that were visible.
    counted: HashSet<(String, String)>,
    /// Only on the start page.
    unfinished: Vec<(Arc<SiteVideo>, Progress)>,
    /// Only on the page of a creator.
    creator: Option<About>,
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
            making: None,
            problem: None,
            missing: vec![],
            few: false,
            not_interested: HashSet::new(),
            counted: HashSet::new(),
            unfinished: vec![],
            creator: None,
        };
        list.refresh(core.library());
        let mut task = list.more(core);
        if what == What::Recommended {
            let make = Task::perform(core.recommend(), move |result| {
                Message::Recommended(id, result.map(Arc::new).map_err(Arc::new))
            });
            let (make, handle) = make.abortable();
            list.making = Some(handle.abort_on_drop());
            task = make;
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
        if *self.what() == What::Recommended {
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
        self.making.is_none()
            && !self.feed.sites().any(|(_, state)| matches!(state, FeedState::Loading))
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

    /// Takes the list that Curiosa made.
    pub fn recommended(&mut self, result: Result<Arc<Recommended>, Arc<LibraryError>>) {
        self.making = None;
        match result {
            Ok(recommended) => {
                self.feed.recommend(&recommended.list);
                self.few = recommended.list.few;
                self.missing.clone_from(&recommended.failed);
            }
            Err(error) => self.problem = Some(error),
        }
    }

    /// Remembers whether someone isn't interested in a recommended video.
    pub fn not_interested(&mut self, card: &SiteVideo, not: bool) {
        if not {
            self.not_interested.insert(key(card));
        } else {
            self.not_interested.remove(&key(card));
        }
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

    /// The creator, and whether someone follows them.
    pub fn creator(&self) -> Option<(&SiteCreator, bool)> {
        self.creator.as_ref().map(|about| (&about.creator, about.subscribed))
    }

    /// Remembers that a card was visible.
    pub fn shown(&mut self, card: &Arc<SiteVideo>, core: &Core) {
        self.feed.shown(card);
        if self.feed.reason(card).is_some() && self.counted.insert(key(card)) {
            core.recommendation_shown(card);
        }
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
                FeedState::Failed(error) if self.feed.failed_first(site) == first => {
                    let retry = Message::Retry(self.id, site.to_owned());
                    let retry = filters::link("Try again", retry);
                    Some(look::notice(&words::error(name(names, site), error), Some(retry)))
                }
                _ => None,
            })
        };
        let any = |test: fn(&FeedState) -> bool| self.feed.sites().any(|(_, state)| test(state));
        let hidden = self.feed.hidden();
        let note = words::hidden_ai(hidden).filter(|_| !self.feed.hides_creator()).map(|words| {
            let show = filters::link("Show them", Message::ShowAi(self.id));
            row![text(words).style(text::secondary), show].spacing(8).align_y(Center)
        });
        let footer: Element<'_> = if self.feed.hides_creator() {
            let show = filters::link("Show them", Message::ShowAi(self.id));
            look::notice(words::HIDDEN_AI_CREATOR, Some(show))
        } else if *self.what() == What::Recommended {
            let is_empty = self.feed.videos().is_empty();
            if self.making.is_some() {
                text("Looking for videos that you may like…").into()
            } else if let Some(problem) = &self.problem {
                text(format!("This didn't work: {problem}.")).into()
            } else if core.sites().is_empty() {
                text("There are no plugins, so there are no sites to show.").into()
            } else if is_empty && all_off(core) {
                text("All sites are turned off in the settings.").into()
            } else if is_empty {
                text(words::NO_RECOMMENDATIONS).into()
            } else {
                text("That's everything. Load it again for other videos.")
                    .style(text::secondary)
                    .into()
            }
        } else if self.feed.sites().next().is_none() {
            if core.sites().is_empty() {
                text("There are no plugins, so there are no sites to show.").into()
            } else {
                let why = match self.what() {
                    What::Favourites => "Log in to a site in the settings to see your favourites.",
                    What::Home(_) if !all_off(core) => "None of your sites has this list.",
                    _ => "All sites are turned off in the settings.",
                };
                text(why).into()
            }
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
        } else if hidden == 0 && any(|state| matches!(state, FeedState::End)) {
            text("Nothing found.").into()
        } else {
            text("").into()
        };
        let top: Option<Element<'_>> = match self.what() {
            What::Recommended => Some(self.home(HomeTab::Recommended, width, pictures)),
            What::Home(HomeSection::Popular) => Some(self.home(HomeTab::Popular, width, pictures)),
            What::Home(HomeSection::Newest) => Some(self.home(HomeTab::Newest, width, pictures)),
            What::Favourites => Some(
                container(look::heading("Favourites", 30.0)).padding(iced::padding::top(18)).into(),
            ),
            What::Search(search) => {
                let missing: Vec<_> = self
                    .feed
                    .sites()
                    .filter_map(|(id, _)| Some((id, search.missing(core.site(id)?.info()))))
                    .collect();
                Some(filters::view(search, self.site.as_ref(), names, &missing, width))
            }
            What::Creator { .. } => self.creator.as_ref().map(|about| {
                about.view(names, pictures, !core.library().incognito(), self.is_loaded())
            }),
        };
        // Without anything in them, they would still have space around them.
        let failures = |first| {
            let mut failed = failed(first).peekable();
            failed.peek().is_some().then(|| column(failed).spacing(8))
        };
        let (above, below) = (failures(true), failures(false));
        let missing = self.missing.iter().map(|(site, error)| {
            let retry = filters::link("Try again", Message::Refresh);
            look::notice(&words::error(name(names, site), error), Some(retry))
        });
        let missing = (!self.missing.is_empty()).then(|| column(missing).spacing(8));
        let few = self.few && !self.feed.videos().is_empty();
        let few = few.then(|| text(words::FEW_SIGNALS).style(text::secondary));
        let keeps = !core.library().incognito();
        let below_card = |card| self.below(card, keeps);
        column![
            top,
            above,
            missing,
            few,
            note,
            card::grid(self.feed.videos(), width, names, pictures, below_card),
            below,
            container(footer).center_x(Fill).padding(20),
        ]
        .spacing(16)
        .into()
    }

    /// What is above the videos of the start page.
    fn home<'a>(&'a self, shown: HomeTab, width: f32, pictures: &'a Pictures) -> Element<'a> {
        let tabs = TABS.map(|(which, words)| tab(words, which, which == shown));
        let more = match shown {
            HomeTab::Recommended => self.carry_on(width, pictures),
            HomeTab::Popular => None,
            HomeTab::Newest => {
                let subscriptions =
                    filters::link("Subscriptions", Message::Go(Place::Subscriptions));
                let words = row![
                    text("Click").style(text::secondary),
                    subscriptions,
                    text("to see just the videos from creators you follow.").style(text::secondary),
                ];
                Some(words.spacing(5).align_y(Center).wrap().into())
            }
        };
        column![row(tabs).spacing(32), more].spacing(16).into()
    }

    /// Why a video is recommended, and a way to say that someone doesn't want such videos.
    fn below<'a>(&'a self, card: &'a Arc<SiteVideo>, keeps: bool) -> Option<Element<'a>> {
        let reason = self.feed.reason(card)?;
        let line = |words: String| {
            let words = text(words).size(SMALL).wrapping(text::Wrapping::None);
            container(words.style(text::secondary)).width(Fill).clip(true)
        };
        let button = |words, not| {
            let button = button(text(words).size(SMALL)).padding(0).style(look::plain);
            button.on_press_with(move || Message::NotInterested(card.clone(), not))
        };
        let (words, button) = if self.not_interested.contains(&key(card)) {
            (line(words::NOT_INTERESTED.into()), Some(button("Undo", false)))
        } else {
            (line(words::reason(reason)), keeps.then(|| button("Not interested", true)))
        };
        Some(row![words, button].spacing(8).into())
    }

    /// The videos that someone did not finish.
    fn carry_on<'a>(&'a self, width: f32, pictures: &'a Pictures) -> Option<Element<'a>> {
        if self.unfinished.is_empty() {
            return None;
        }
        let count = if width < TWO_UNFINISHED { 1 } else { 2 };
        let cards = self.unfinished.iter().take(count);
        let cards = cards.map(|(card, progress)| card::unfinished(card, *progress, pictures));
        let title = look::heading("Carry on watching", 26.0);
        let cards = container(row(cards).spacing(20)).padding(iced::padding::bottom(8));
        Some(column![title, cards].spacing(12).into())
    }
}

/// The name of a list on the start page, with a line below the one that is visible.
fn tab<'a>(words: &'a str, which: HomeTab, shown: bool) -> Element<'a> {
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
        .on_press(Message::Home(which))
        .into()
}

/// What tells videos apart.
fn key(card: &SiteVideo) -> (String, String) {
    (card.site.clone(), card.item.id.clone())
}

/// Whether someone turned every site off.
fn all_off(core: &Core) -> bool {
    let off = core.library().settings().sites_off;
    core.sites().iter().all(|site| off.contains(&site.info().id))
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
        let facts = [
            Some(format!("On {}", name(names, &self.creator.site))),
            details.and_then(|details| details.videos).map(|videos| format!("{videos} videos")),
            details
                .and_then(|details| details.subscribers)
                .map(|subscribers| format!("{} subscribers there", words::count(subscribers))),
        ];
        let facts = facts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let description = details.and_then(|details| details.description.as_deref());
        let description = description.map(|words| text(words).width(Fill));
        let copy = details.map(|details| {
            look::action(Icon::Link, "Copy link").on_press(Message::Copy(details.url.clone()))
        });
        let refresh = look::action(Icon::Refresh, "Load again")
            .on_press_maybe(loaded.then_some(Message::Refresh));
        let subscribe = subscribe(&self.creator, self.subscribed, keeps);
        let words = if self.ai { "Not AI" } else { "Mark as AI" };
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
        column![head, look::heading("Videos", 22.0)]
            .spacing(22)
            .padding(iced::padding::top(24))
            .into()
    }
}

/// `keeps` says whether the library takes new subscriptions.
pub fn subscribe<'a>(creator: &SiteCreator, subscribed: bool, keeps: bool) -> look::Button<'a> {
    let (words, font) =
        if subscribed { ("Subscribed", look::MEDIUM) } else { ("Subscribe", look::BOLD) };
    look::filled(words, font)
        .style(if subscribed { look::secondary } else { look::primary })
        .on_press_maybe(
            (keeps || subscribed).then(|| Message::Subscribe(creator.clone(), !subscribed)),
        )
}

pub fn name<'a>(names: &'a Names, site: &'a str) -> &'a str {
    names.get(site).map_or(site, String::as_str)
}
