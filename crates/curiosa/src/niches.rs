//! Niches: the page to find them, and what other pages show of them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use curiosa_core::types::{Niche, NichePage};
use curiosa_core::{CallError, Core, FeedState, Library, NicheList, PageRequest, SiteNiche, l10n};
use iced::widget::{button, column, container, row, sensor, text, text_input};
use iced::{Center, Fill, Task, padding, task};

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, filters, list, watch, words};

pub const SEARCH: &str = "niches";
const SPACING: f32 = 20.0;
/// Niches are at least this wide, if the window is.
const WIDTH: f32 = 320.0;
const PICTURE: f32 = 72.0;

#[derive(Debug, Clone)]
pub enum Message {
    Typed(u64, String),
    /// Searches for what was typed.
    Search(u64),
    More(u64),
    Retry(u64, String),
    /// With how many searches there were before it.
    Loaded(u64, usize, String, Result<NichePage, Arc<CallError>>),
}

impl Message {
    pub fn is_for(&self, page: u64) -> bool {
        let (Self::Typed(id, _)
        | Self::Search(id)
        | Self::More(id)
        | Self::Retry(id, _)
        | Self::Loaded(id, ..)) = self;
        *id == page
    }
}

/// Where someone searches for niches and follows them.
pub struct Page {
    pub id: u64,
    pub scroll: f32,
    typed: String,
    list: NicheList,
    searches: usize,
    /// How many pages have arrived.
    pages: usize,
    /// By site. Loading stops when these are dropped.
    loading: HashMap<String, task::Handle>,
    /// The site and ID of those that someone follows.
    followed: HashSet<(String, String)>,
}

impl Page {
    /// Starts to load the first niches.
    pub fn new(id: u64, core: &Core) -> (Self, Task<Message>) {
        let mut page = Self {
            id,
            scroll: 0.0,
            typed: String::new(),
            list: core.niche_list(""),
            searches: 0,
            pages: 0,
            loading: HashMap::new(),
            followed: HashSet::new(),
        };
        page.refresh(core.library());
        let load = page.more(core);
        (page, load)
    }

    /// Asks the library again, because other pages can change it.
    pub fn refresh(&mut self, library: &Library) {
        let followed = watch::log_problem(library.followed_niches()).unwrap_or_default();
        self.followed = followed.into_iter().map(|niche| (niche.site, niche.item.id)).collect();
    }

    fn more(&mut self, core: &Core) -> Task<Message> {
        let requests = self.list.more();
        self.load(requests, core)
    }

    fn load(
        &mut self,
        requests: impl IntoIterator<Item = PageRequest>,
        core: &Core,
    ) -> Task<Message> {
        let (id, searches) = (self.id, self.searches);
        let tasks = requests.into_iter().map(|request| {
            let site = request.site.clone();
            let loading = site.clone();
            let page = core.niches(self.list.words(), request);
            let task = Task::perform(page, move |result| {
                Message::Loaded(id, searches, site.clone(), result.map_err(Arc::new))
            });
            let (task, handle) = task.abortable();
            self.loading.insert(loading, handle.abort_on_drop());
            task
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    pub fn update(&mut self, message: Message, core: &Core) -> Task<Message> {
        match message {
            Message::Typed(_, words) => self.typed = words,
            Message::Search(_) => {
                self.loading.clear();
                self.searches += 1;
                self.list = core.niche_list(&self.typed);
                return self.more(core);
            }
            Message::More(_) => return self.more(core),
            Message::Retry(_, site) => {
                let request = self.list.retry(&site);
                return self.load(request, core);
            }
            Message::Loaded(_, searches, site, result) if searches == self.searches => {
                match &result {
                    Ok(page) => log::info!("{site}: page with {} niches", page.items.len()),
                    Err(error) => log::info!("{site}: {}", words::error(&site, error)),
                }
                self.pages += 1;
                self.list.loaded(&site, result);
            }
            // Of the search before.
            Message::Loaded(..) => {}
        }
        Task::none()
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        keeps: bool,
        core: &Core,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let id = self.id;
        let failed = self.list.sites().filter_map(|(site, state)| match state {
            FeedState::Failed(error) => {
                let retry = crate::Message::Niches(Message::Retry(id, site.to_owned()));
                let retry = filters::link(l10n().try_again(), retry);
                Some(look::notice(&words::error(list::name(names, site), error), Some(retry)))
            }
            _ => None,
        });
        let field = text_input(&l10n().search_niches(), &self.typed)
            .id(SEARCH)
            .on_input(move |words| crate::Message::Niches(Message::Typed(id, words)))
            .on_submit(crate::Message::Niches(Message::Search(id)))
            .size(17)
            .padding(0)
            .style(look::field);

        let columns = ((width + SPACING) / (WIDTH + SPACING)).floor().max(1.0);
        let one = (width - (columns - 1.0) * SPACING) / columns;
        let rows = self.list.niches().chunks(columns as usize).map(|niches| {
            let niches = niches.iter().map(|niche| self.niche(niche, one, keeps, names, pictures));
            row(niches).spacing(SPACING).into()
        });
        let end = text(words::niches_end(core, &self.list)).style(text::secondary);
        let more = self.list.sites().any(|(_, state)| matches!(state, FeedState::More));
        let end: Element<'_> = if more {
            sensor(end)
                .key((self.searches, self.pages))
                .anticipate(1000)
                .on_show(move |_| crate::Message::Niches(Message::More(id)))
                .into()
        } else {
            end.into()
        };
        let title = container(look::heading(l10n().find_niches(), 30.0)).center_y(look::HEIGHT);
        column![title, look::with_icon(Icon::Search, field)]
            .extend(failed)
            .push(column(rows).spacing(SPACING))
            .push(container(end).center_x(Fill).padding(20))
            .spacing(16)
            .padding(padding::vertical(18))
            .into()
    }

    fn niche<'a>(
        &self,
        niche: &'a Arc<SiteNiche>,
        width: f32,
        keeps: bool,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let followed = self.followed.contains(&(niche.site.clone(), niche.item.id.clone()));
        let facts = text(words::about_niche(list::name(names, &niche.site), &niche.item));
        let about = column![
            text(&niche.item.name).font(look::BOLD).line_height(1.2),
            facts.size(15).style(text::secondary),
        ];
        let follow = follow_link(niche, followed, keeps);
        let open = button(row![picture(niche, PICTURE, pictures), about.width(Fill)].spacing(12))
            .padding(0)
            .width(Fill)
            .style(look::plain)
            .on_press(open(niche));
        row![open, follow].spacing(12).align_y(Center).width(width).into()
    }
}

/// All that is known of a niche before its site is asked.
pub fn only_named(site: &str, id: &str, name: &str) -> SiteNiche {
    let item = Niche {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        picture: None,
        members: None,
        videos: None,
    };
    SiteNiche { site: site.to_owned(), item }
}

fn open(SiteNiche { site, item }: &SiteNiche) -> crate::Message {
    crate::Message::Niche(site.clone(), item.id.clone(), item.name.clone())
}

fn picture<'a>(niche: &SiteNiche, size: f32, pictures: &'a Pictures) -> Element<'a> {
    let picture = card::picture(niche.item.picture.as_deref(), size, size, pictures);
    match &niche.item.picture {
        Some(url) => {
            let show = crate::Message::Avatar(niche.site.clone(), url.clone());
            sensor(picture).key(url.clone()).on_show(move |_| show.clone()).into()
        }
        None => picture,
    }
}

/// `keeps` says whether the library takes new ones.
fn follow_message(niche: &SiteNiche, followed: bool, keeps: bool) -> Option<crate::Message> {
    (keeps || followed).then(|| crate::Message::FollowNiche(niche.clone(), !followed))
}

/// Follows a niche, or stops that. It is as wide as its words.
fn follow_link<'a>(niche: &SiteNiche, followed: bool, keeps: bool) -> look::Button<'a> {
    let (words, style): (_, fn(&_, _) -> _) =
        if followed { (l10n().following(), look::plain) } else { (l10n().follow(), look::link) };
    button(container(text(words).font(look::BOLD)).center_y(Fill))
        .height(look::HEIGHT)
        .padding(0)
        .style(style)
        .on_press_maybe(follow_message(niche, followed, keeps))
}

/// One that someone follows, in a narrow list.
pub fn line<'a>(niche: &'a SiteNiche, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
    let name = text(&niche.item.name).font(look::BOLD).line_height(1.2);
    let site = text(list::name(names, &niche.site)).style(text::secondary);
    let content = row![picture(niche, 40.0, pictures), column![name, site].width(Fill)];
    button(content.spacing(12).align_y(Center))
        .padding([6, 0])
        .width(Fill)
        .style(look::plain)
        .on_press(open(niche))
        .into()
}

/// What is above the videos of a niche.
pub fn about<'a>(
    niche: &'a SiteNiche,
    followed: bool,
    keeps: bool,
    loaded: bool,
    names: &'a Names,
    pictures: &'a Pictures,
) -> Element<'a> {
    let SiteNiche { site, item } = niche;
    let facts = words::about_niche(list::name(names, site), item);
    let description = item.description.as_deref().map(|words| text(words).width(Fill));
    let (words, font, style): (_, _, fn(&_, _) -> _) = if followed {
        (l10n().following(), look::MEDIUM, look::secondary)
    } else {
        (l10n().follow(), look::BOLD, look::primary)
    };
    let follow = look::filled(words, font)
        .style(style)
        .on_press_maybe(follow_message(niche, followed, keeps));
    let refresh = look::action(Icon::Refresh, l10n().load_again())
        .on_press_maybe(loaded.then_some(crate::Message::Refresh));
    let about = column![
        look::heading(&item.name, 38.0),
        text(facts).style(text::secondary),
        description,
        container(row![follow, refresh].spacing(14)).padding(padding::top(6)),
    ];
    let size = list::AVATAR;
    let picture = item.picture.as_deref().map(|url| card::picture(Some(url), size, size, pictures));
    let head = row![picture, about.spacing(4).width(Fill)].spacing(22).align_y(Center);
    column![head, look::heading(l10n().videos(), 22.0)].spacing(22).padding(padding::top(24)).into()
}

/// The niches of a video, by name. A press on one shows them all with buttons to follow them.
pub fn names<'a>(niches: &'a [(SiteNiche, bool)], show: &crate::Message) -> Option<Element<'a>> {
    let names = niches.iter().map(|(niche, followed)| {
        let style = if *followed { look::link } else { look::plain };
        button(text(&niche.item.name).size(15).font(look::MEDIUM))
            .padding([4, 10])
            .style(move |theme, status| {
                style(theme, status).with_background(look::panel_color(theme))
            })
            .on_press(show.clone())
            .into()
    });
    (!niches.is_empty()).then(|| row(names).spacing(8).wrap().vertical_spacing(8).into())
}

/// The same with buttons to follow them.
pub fn choose<'a>(
    niches: &'a [(SiteNiche, bool)],
    keeps: bool,
    close: crate::Message,
) -> Element<'a> {
    let rows = niches.iter().map(|(niche, followed)| {
        let name = container(text(&niche.item.name)).center_y(Fill);
        let name = button(name)
            .height(look::HEIGHT)
            .padding(0)
            .width(Fill)
            .style(look::plain)
            .on_press(open(niche));
        row![name, follow_link(niche, *followed, keeps)].spacing(12).into()
    });
    let close = look::icon_button(Icon::Close, 20.0, |theme| theme.palette().text).on_press(close);
    let title = text(l10n().niches_of_short()).font(look::BOLD).width(Fill);
    let head = row![title, close].align_y(Center);
    let content = column![head].extend(rows);
    let content = container(content).padding([4, 12]).width(Fill).style(look::panel);
    container(content).padding([8, 0]).into()
}

/// Whether someone follows none, but could.
pub fn invites(core: &Core) -> bool {
    let library = core.library();
    let followed = watch::log_problem(library.followed_niches()).unwrap_or_default();
    followed.is_empty() && !library.incognito() && !core.sites_with_niches().is_empty()
}

/// Invites someone who follows none to choose some, for Shorts.
pub fn invitation<'a>() -> Element<'a> {
    let why = l10n().follow_niches_for_shorts();
    let (title, why) = words::split(&why);
    let find = filters::link(l10n().find_niches(), crate::Message::FindNiches);
    let words = column![text(title.to_owned()).font(look::BOLD), text(why.to_owned()), find];
    container(words).padding(padding::all(14).bottom(4)).width(Fill).style(look::panel).into()
}
