//! Curiosa's window.

#![allow(missing_docs, reason = "only the program itself and its tests use this")]

mod card;
mod controls;
mod discussion;
mod list;
mod look;
mod pictures;
mod watch;
mod words;

use std::sync::Arc;

use curiosa_core::types::{CommentPage, Link, Video, VideoPage};
use curiosa_core::{CallError, Core, Search, SiteVideo, What};
use iced::advanced::widget::{operate, operation::focusable::unfocus};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    button, column, container, image, operation, responsive, row, scrollable, stack, text,
    text_input,
};
use iced::{Center, Color, Fill, Subscription, Task, Theme, clipboard, mouse, theme, window};

use card::Names;
use list::List;
use look::Icon;
use pictures::Pictures;
use watch::{Sound, Watch};

type Element<'a> = curiosa_video::Element<'a, Message>;

const SCROLL: &str = "page";
const SEARCH: &str = "search";
const PADDING: f32 = 24.0;
/// The menu at the left.
const MENU: f32 = 206.0;
const SMALL_MENU: f32 = 52.0;
/// Narrower windows only show the menu's icons.
const NARROW: f32 = 900.0;

/// Opens the window, and returns when it is closed. With words, it starts with a search.
pub fn run(core: Core, words: &str) -> iced::Result {
    // The name in the system's sound settings.
    gstreamer::glib::set_application_name("Curiosa");
    let words = words.trim().to_owned();
    iced::application(move || App::new(core.clone(), &words), App::update, App::view)
        // Without the title of the video, because others can see it in lists of windows.
        .title("Curiosa")
        .subscription(App::subscription)
        .theme(|_: &App| look::theme())
        .settings(iced::Settings {
            fonts: look::FONTS.map(Into::into).to_vec(),
            default_font: look::FONT,
            default_text_size: look::TEXT.into(),
            ..Default::default()
        })
        // The video is beneath the window.
        .style(|_, theme: &Theme| theme::Style {
            background_color: Color::TRANSPARENT,
            ..theme::default(theme)
        })
        .window(window::Settings {
            size: (1280.0, 800.0).into(),
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: "curiosa".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

struct App {
    core: Core,
    /// The names of the sites.
    names: Names,
    typed: String,
    /// The last one is visible, and the others are behind it. There is always one.
    pages: Vec<Page>,
    next_id: u64,
    pictures: Pictures,
    sound: Sound,
    fullscreen: bool,
    /// Shows the search above a video, where it is hidden otherwise.
    searching: bool,
    /// Something to tell, until the next page.
    notices: Vec<String>,
}

enum Page {
    List(Box<List>),
    /// With the ID of the video.
    Watch(Box<Watch>, String),
}

#[derive(Debug, Clone)]
enum Message {
    Typed(String),
    Submit,
    Search(String),
    /// The site, ID and name of a creator.
    Creator(String, String, String),
    /// The site that knows the address that was typed, and what is there.
    Found(Option<(String, Link)>),
    Home,
    /// Goes to the field for searching.
    OpenSearch,
    Back,
    Scrolled(f32),
    Page(u64, String, Result<VideoPage, Arc<CallError>>),
    More(u64),
    Retry(u64, String),
    Shown(Arc<SiteVideo>),
    Hidden,
    Picture(String, Option<image::Handle>),
    Open(Arc<SiteVideo>),
    Details(u64, Result<Arc<Video>, Arc<CallError>>),
    Comments(u64, Result<CommentPage, Arc<CallError>>),
    Reload,
    /// Back to the top of the page.
    ScrollUp,
    Copy(String),
    Watch(watch::Message),
    Fullscreen,
    Key(keyboard::Event),
}

impl App {
    fn new(core: Core, words: &str) -> (Self, Task<Message>) {
        let failed = core.failed().iter();
        let failed =
            failed.map(|(file, error)| format!("{} doesn't work: {error}", file.display()));
        let settings = core.library().settings();
        let sites = core.sites().iter().map(|site| site.info());
        let mut app = Self {
            notices: failed.collect(),
            names: sites.map(|info| (info.id.clone(), info.name.clone())).collect(),
            core,
            typed: String::new(),
            pages: vec![],
            next_id: 0,
            pictures: Pictures::default(),
            sound: Sound { volume: settings.volume, muted: settings.muted },
            fullscreen: false,
            searching: false,
        };
        let task = if words.is_empty() { app.list(What::Home) } else { app.search(words.into()) };
        (app, task)
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Shows a new page. The one before stays behind it.
    fn push(&mut self, page: Page) -> Task<Message> {
        if let Some(Page::Watch(watch, _)) = self.pages.last_mut() {
            watch.stop();
        }
        if !self.pages.is_empty() {
            self.notices.clear();
        }
        self.searching = false;
        self.pages.push(page);
        // At the start, one can type at once.
        if self.next_id == 1 { operation::focus(SEARCH) } else { self.scroll(0.0) }
    }

    /// All pages share one scrollable, so each new one has to set its position.
    fn scroll(&self, y: f32) -> Task<Message> {
        // Otherwise the player's keys would still type into the search.
        let unfocus = operate(unfocus());
        operation::scroll_to(SCROLL, scrollable::AbsoluteOffset { x: 0.0, y }).chain(unfocus)
    }

    fn list(&mut self, what: What) -> Task<Message> {
        let (list, load) = List::new(self.id(), what, &self.core);
        Task::batch([self.push(Page::List(Box::new(list))), load])
    }

    fn search(&mut self, words: String) -> Task<Message> {
        self.typed.clone_from(&words);
        if words.contains("://") {
            if self.pages.is_empty() {
                // Something has to be behind the video.
                return Task::batch([self.list(What::Home), Task::done(Message::Search(words))]);
            }
            return Task::perform(self.core.find(words), |found| {
                Message::Found(found.unwrap_or_default())
            });
        }
        self.list(What::Search(Search::new(words)))
    }

    fn open(
        &mut self,
        site: (String, String),
        video: String,
        item: Option<curiosa_core::types::VideoItem>,
    ) -> Task<Message> {
        let (watch, load) = Watch::new(self.id(), site, &video, item, &self.core);
        Task::batch([self.push(Page::Watch(Box::new(watch), video)), load])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Typed(words) => self.typed = words,
            Message::Submit => {
                let words = self.typed.trim().to_owned();
                if !words.is_empty() {
                    return self.search(words);
                }
            }
            Message::Search(words) => return self.search(words),
            Message::Creator(site, id, name) => {
                return self.list(What::Creator { site, id, name });
            }
            Message::Found(Some((site, Link::Video(video)))) => {
                return self.open(self.named(site), video, None);
            }
            Message::Found(Some((site, Link::Creator(id)))) => {
                // The name is only known after its page is loaded.
                let name = id.rsplit('/').next().unwrap_or(&id).to_owned();
                return self.list(What::Creator { site, id, name });
            }
            Message::Found(None) => {
                self.notices = vec!["This is not an address that Curiosa knows.".into()];
            }
            Message::Home => {
                self.typed.clear();
                self.pages.clear();
                return self.list(What::Home);
            }
            Message::OpenSearch => {
                self.searching = true;
                return Task::batch([operation::focus(SEARCH), operation::select_all(SEARCH)]);
            }
            Message::Back => return self.back(),
            Message::Scrolled(y) => match self.pages.last_mut() {
                Some(Page::List(list)) => list.scroll = y,
                Some(Page::Watch(watch, _)) => watch.scroll = y,
                None => {}
            },
            Message::Page(id, site, result) => {
                if let Some(list) = self.list_with(id) {
                    list.loaded(&site, result);
                }
            }
            Message::More(id) => {
                let core = self.core.clone();
                if let Some(list) = self.list_with(id) {
                    return list.more(&core);
                }
            }
            Message::Retry(id, site) => {
                let core = self.core.clone();
                if let Some(list) = self.list_with(id) {
                    return list.retry(&site, &core);
                }
            }
            Message::Shown(card) => {
                if let Some(Page::List(list)) = self.pages.last_mut() {
                    list.shown(&card);
                }
                if let Some(url) = card.item.thumbnail.clone() {
                    let load = self.pictures.load(&self.core, &card, url);
                    return load.map(|(url, handle)| Message::Picture(url, handle));
                }
            }
            Message::Hidden => {}
            Message::Picture(url, handle) => self.pictures.loaded(&url, handle),
            Message::Open(card) => {
                let site = self.named(card.site.clone());
                return self.open(site, card.item.id.clone(), Some(card.item.clone()));
            }
            Message::Details(id, result) => {
                let sound = self.sound;
                // One behind another page is loaded again when it is visible again.
                if let Some(Page::Watch(watch, _)) = self.pages.last_mut()
                    && watch.id == id
                {
                    return watch.loaded(result, sound, &self.core);
                }
            }
            Message::Comments(id, result) => {
                for page in &mut self.pages {
                    if let Page::Watch(watch, _) = page
                        && watch.id == id
                    {
                        watch.discussion.loaded(result);
                        break;
                    }
                }
            }
            Message::Reload => return self.reload(),
            Message::ScrollUp => return self.scroll(0.0),
            Message::Copy(url) => return clipboard::write(url),
            Message::Watch(message) => return self.watch(message),
            Message::Fullscreen => return self.set_fullscreen(!self.fullscreen),
            Message::Key(event) => return self.key(event),
        }
        Task::none()
    }

    /// The ID of a site with its name.
    fn named(&self, site: String) -> (String, String) {
        let name = self.core.site_name(&site).to_owned();
        (site, name)
    }

    /// Lets the player do something, and remembers the volume.
    fn watch(&mut self, message: watch::Message) -> Task<Message> {
        let Some(Page::Watch(watch, _)) = self.pages.last_mut() else { return Task::none() };
        let save = matches!(message, watch::Message::Volume(_) | watch::Message::ToggleMute);
        let task = watch.update(message, &mut self.sound, &self.core);
        if save {
            let Sound { volume, muted } = self.sound;
            let result = self.core.library().change_settings(|settings| {
                settings.volume = volume;
                settings.muted = muted;
            });
            if let Err(error) = result {
                log::warn!("{error}");
            }
        }
        task
    }

    fn list_with(&mut self, id: u64) -> Option<&mut List> {
        self.pages.iter_mut().find_map(|page| match page {
            Page::List(list) if list.id == id => Some(&mut **list),
            _ => None,
        })
    }

    fn back(&mut self) -> Task<Message> {
        if self.pages.len() < 2 {
            return Task::none();
        }
        self.pages.pop();
        self.searching = false;
        self.notices.clear();
        let window = if self.fullscreen { self.set_fullscreen(false) } else { Task::none() };
        let y = match self.pages.last() {
            Some(Page::List(list)) => {
                self.typed = match list.what() {
                    What::Search(search) => search.words.clone(),
                    _ => String::new(),
                };
                list.scroll
            }
            Some(Page::Watch(watch, _)) => watch.scroll,
            None => 0.0,
        };
        Task::batch([window, self.scroll(y), self.reload()])
    }

    /// Loads the visible video again. Lists stay as they are.
    fn reload(&mut self) -> Task<Message> {
        match self.pages.last_mut() {
            Some(Page::Watch(watch, video)) => watch.reload(video, &self.core),
            _ => Task::none(),
        }
    }

    fn set_fullscreen(&mut self, fullscreen: bool) -> Task<Message> {
        self.fullscreen = fullscreen;
        let mode = if fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed };
        let window = window::latest().and_then(move |id| window::set_mode(id, mode));
        let y = match self.pages.last() {
            Some(Page::Watch(watch, _)) => watch.scroll,
            _ => 0.0,
        };
        // The page was gone in the meantime.
        if fullscreen { window } else { Task::batch([window, self.scroll(y)]) }
    }

    fn key(&mut self, event: keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return Task::none();
        };
        if modifiers.alt() && key == Key::Named(Named::ArrowLeft) {
            return self.back();
        }
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return Task::none();
        }
        if key == Key::Named(Named::Escape) {
            if let Some(Page::Watch(watch, _)) = self.pages.last()
                && watch.menu_open
            {
                return self.watch(watch::Message::ToggleMenu);
            }
            if self.fullscreen {
                return self.set_fullscreen(false);
            }
            if self.searching && matches!(self.pages.last(), Some(Page::Watch(..))) {
                self.searching = false;
                return operate(unfocus());
            }
            return self.back();
        }
        if key.as_ref() == Key::Character("/") && !self.fullscreen {
            return self.update(Message::OpenSearch);
        }
        let volume = self.sound.volume;
        let message = match key.as_ref() {
            Key::Named(Named::Space) | Key::Character("k") => watch::Message::TogglePlay,
            Key::Named(Named::ArrowLeft) => watch::Message::Skip(-10.0),
            Key::Named(Named::ArrowRight) => watch::Message::Skip(10.0),
            Key::Named(Named::ArrowUp) => watch::Message::Volume(volume + 0.05),
            Key::Named(Named::ArrowDown) => watch::Message::Volume(volume - 0.05),
            Key::Character("m") => watch::Message::ToggleMute,
            Key::Character("f") => return self.set_fullscreen(!self.fullscreen),
            Key::Character("<") => watch::Message::ChangeSpeed(-1),
            Key::Character(">") => watch::Message::ChangeSpeed(1),
            Key::Character("c") => watch::Message::ToggleSubtitles,
            Key::Character("q") => watch::Message::ToggleMenu,
            Key::Character("s") => watch::Message::ToggleSubscribed,
            Key::Character("p") => watch::Message::TogglePlaylists,
            _ => return Task::none(),
        };
        self.watch(message)
    }

    fn subscription(&self) -> Subscription<Message> {
        let back = iced::event::listen_with(|event, _, _| match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back)) => {
                Some(Message::Back)
            }
            _ => None,
        });
        let watch = match self.pages.last() {
            Some(Page::Watch(watch, _)) => watch.subscription().map(Message::Watch),
            _ => Subscription::none(),
        };
        Subscription::batch([keyboard::listen().map(Message::Key), back, watch])
    }

    fn view(&self) -> Element<'_> {
        if self.fullscreen
            && let Some(Page::Watch(watch, _)) = self.pages.last()
        {
            return watch.player(true);
        }
        responsive(move |size| {
            let small = size.width < NARROW;
            row![self.menu(small), self.content()].into()
        })
        .into()
    }

    /// Where one can go, at the left of every page.
    fn menu(&self, small: bool) -> Element<'_> {
        let watching = matches!(self.pages.last(), Some(Page::Watch(..)));
        let home =
            matches!(self.pages.last(), Some(Page::List(list)) if *list.what() == What::Home);
        let item = |icon, name: &'static str, message, chosen: bool| {
            let color = if chosen {
                |theme: &Theme| theme.extended_palette().primary.base.text
            } else {
                |theme: &Theme| theme.palette().text
            };
            let name = (!small).then(|| {
                let font = if chosen { look::BOLD } else { look::FONT };
                text(name).size(17).font(font)
            });
            let content = row![look::icon(icon, 20.0, color)].push(name).spacing(12);
            button(content.align_y(Center).height(Fill))
                .padding([0.0, 16.0])
                .width(Fill)
                .height(look::HEIGHT)
                .style(if chosen { look::chosen } else { look::plain })
                .on_press(message)
        };
        let name = (!small).then(|| container(look::name(34.0)).padding([12.0, 16.0]));
        let back = (self.pages.len() > 1).then(|| item(Icon::Back, "Back", Message::Back, false));
        let search = watching.then(|| item(Icon::Search, "Search", Message::OpenSearch, false));
        let items = column![name, item(Icon::Home, "Home", Message::Home, home), search, back];
        container(items)
            .width(if small { SMALL_MENU } else { MENU })
            .height(Fill)
            .padding([6.0, 0.0])
            .style(look::panel)
            .into()
    }

    fn content(&self) -> Element<'_> {
        let watching = matches!(self.pages.last(), Some(Page::Watch(..)));
        let search = (!watching || self.searching).then(|| {
            let field = text_input("Search every site, or paste an address", &self.typed)
                .id(SEARCH)
                .on_input(Message::Typed)
                .on_submit(Message::Submit)
                .size(17)
                .padding(0)
                .style(look::field);
            let icon = look::icon(Icon::Search, 20.0, |theme| theme.palette().text);
            container(row![icon, field].spacing(10).align_y(Center))
                .padding([0.0, 14.0])
                .center_y(look::HEIGHT)
                .style(look::panel)
                .into()
        });
        let notices = self.notices.iter().map(|notice| {
            container(text(notice)).padding([10, 14]).width(Fill).style(look::panel).into()
        });
        let top: Vec<Element<'_>> = search.into_iter().chain(notices).collect();
        let top = (!top.is_empty()).then(|| column(top).spacing(8).padding([14.0, PADDING]));
        let page = responsive(move |size| {
            let width = size.width - 2.0 * PADDING;
            let (page, padding, bar) = match self.pages.last() {
                Some(Page::List(list)) => {
                    (list.view(width, &self.names, &self.pictures), PADDING, None)
                }
                Some(Page::Watch(watch, _)) => {
                    let page = watch.view(size.width, size.height, &self.names, &self.pictures);
                    let height = Watch::video_height(size.width, size.height);
                    (page, 0.0, watch.shows_bar(height).then(|| watch.bar()).flatten())
                }
                None => (text("").into(), 0.0, None),
            };
            let page = scrollable(container(page).padding([0.0, padding]).width(Fill))
                .id(SCROLL)
                .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
                .width(Fill)
                .height(Fill)
                .style(look::scrollbar);
            stack![page].push(bar).into()
        });
        container(column![top, page])
            .width(Fill)
            .height(Fill)
            // Everything but the video, which cuts a hole into it.
            .style(|theme: &Theme| container::background(theme.palette().background))
            .into()
    }
}
