//! Curiosa's window.

#![allow(missing_docs, reason = "only the program itself and its tests use this")]

mod accounts;
mod animation;
mod card;
mod colors;
mod controls;
mod discussion;
mod downloads;
mod filters;
mod history;
mod licenses;
mod list;
mod lock;
mod look;
mod menu;
mod niches;
mod pictures;
mod playlists;
mod plugins;
mod power;
mod preview;
mod reach;
mod settings;
mod shorts;
mod site;
mod subscriptions;
mod watch;
mod welcome;
mod words;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use curiosa_core::types::{CommentPage, Creator, HomeSection, Link, Niche, Video, VideoPage};
use curiosa_core::{
    Answer, CHECK, CHECK_AGAIN, CHECK_NOW, CallError, Checked, Core, LibraryError, Look, Search,
    SiteCreator, SiteNiche, SiteVideo, What, l10n,
};
use curiosa_video::{ColorSupport, Event, State};
use futures::channel::mpsc::Sender;
use iced::advanced::widget::{operate, operation::focusable::unfocus};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    column, container, image, mouse_area, operation, responsive, row, scrollable, stack, text,
    text_input,
};
use iced::{Center, Color, Fill, Subscription, Task, Theme, clipboard, mouse, theme, window};

use accounts::Accounts;
use card::Names;
use downloads::Downloads;
use history::History;
use list::List;
use lock::Lock;
use look::Icon;
use pictures::Pictures;
use playlists::Playlists;
use plugins::Plugins;
use preview::Preview;
use settings::Settings;
use subscriptions::Subscriptions;
use watch::{Sound, Watch};

type Element<'a> = curiosa_video::Element<'a, Message>;

const SCROLL: &str = "page";
const SEARCH: &str = "search";
const PADDING: f32 = 24.0;
/// Narrower windows only show the menu's icons.
const NARROW: f32 = 900.0;
/// How long the window is not in use before it locks, if someone wants that.
const AWAY: Duration = Duration::from_secs(5 * 60);

/// With the version, for people who report a problem.
pub const NAME: &str = concat!("Curiosa ", env!("CARGO_PKG_VERSION"));

/// Opens the window, and returns when it is closed. With words, it starts with a search.
pub fn run(core: Core, words: &str) -> iced::Result {
    run_with(core, words, curiosa_video::color_support)
}

/// The same, on a desktop that shows colors like this one. Tests have no GPU that could correct them.
pub fn run_with(core: Core, words: &str, colors: colors::FindOut) -> iced::Result {
    // The name in the system's sound settings.
    gstreamer::glib::set_application_name("Curiosa");
    let words = words.trim().to_owned();
    iced::application(move || App::new(core.clone(), &words, colors), App::update, App::view)
        // Without the title of the video, because others can see it in lists of windows.
        .title("Curiosa")
        .subscription(App::subscription)
        .theme(|app: &App| look::theme(app.core.library().incognito()))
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
                // Desktops find the name and icon by this. It is also the name of the Flatpak.
                application_id: "io.github.ladysharkyshark.curiosa".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

/// The names of the sites, by ID.
fn names(core: &Core) -> impl Iterator<Item = (String, String)> + use<> {
    core.sites().into_iter().map(|site| (site.info().id.clone(), site.info().name.clone()))
}

struct App {
    core: Core,
    /// The names of the sites.
    names: Names,
    typed: String,
    /// The last one is visible, and the others are behind it. There is always one.
    pages: Vec<Page>,
    next_id: u64,
    /// The video that goes on in the corner after its page was closed. One behind other pages can go on
    /// too, but only one video plays at a time.
    left: Option<(Box<Watch>, String)>,
    pictures: Pictures,
    accounts: Accounts,
    plugins: Plugins,
    options: site::Options,
    sound: Sound,
    shorts_muted: bool,
    fullscreen: bool,
    /// Shows the search above a video, where it is hidden otherwise.
    searching: bool,
    /// Something to tell, until the next page.
    notices: Vec<String>,
    /// What plays after this video.
    queue: VecDeque<Arc<SiteVideo>>,
    /// How many videos of the subscriptions are new.
    new: u32,
    /// What to search for once someone has gone past the welcome of a new app. Until then, nothing asks
    /// the sites for anything.
    welcome: Option<String>,
    /// Hides everything until someone types the password.
    lock: Option<Lock>,
    /// Since when another window is in use. This clock also goes on while the computer sleeps.
    away: Option<SystemTime>,
    find_colors: colors::FindOut,
    /// What the desktop does with the colors of videos, once that is known.
    colors: Option<ColorSupport>,
}

enum Page {
    List(Box<List>),
    /// With the ID of the video.
    Watch(Box<Watch>, String),
    Subscriptions(Box<Subscriptions>),
    /// Where someone finds niches.
    Niches(Box<niches::Page>),
    Playlists(Box<Playlists>),
    History(Box<History>),
    Downloads(Box<Downloads>),
    Settings(Box<Settings>),
    /// It has no scrollbar, so this is always 0.
    Shorts(Box<shorts::Page>, f32),
}

impl Page {
    fn scroll(&mut self) -> &mut f32 {
        match self {
            Self::List(page) => &mut page.scroll,
            Self::Watch(page, _) => &mut page.scroll,
            Self::Subscriptions(page) => &mut page.scroll,
            Self::Niches(page) => &mut page.scroll,
            Self::Playlists(page) => &mut page.scroll,
            Self::History(page) => &mut page.scroll,
            Self::Downloads(page) => &mut page.scroll,
            Self::Settings(page) => &mut page.scroll,
            Self::Shorts(_, scroll) => scroll,
        }
    }

    /// Where in the menu it is.
    fn place(&self) -> Option<Place> {
        match self {
            Self::List(list) => matches!(list.what(), What::Home(_)).then_some(Place::Home),
            Self::Watch(..) | Self::Niches(_) => None,
            Self::Subscriptions(_) => Some(Place::Subscriptions),
            Self::Playlists(_) => Some(Place::Playlists),
            Self::History(_) => Some(Place::History),
            Self::Downloads(_) => Some(Place::Downloads),
            Self::Settings(_) => Some(Place::Settings),
            Self::Shorts(..) => Some(Place::Shorts),
        }
    }

    /// Whether it is a list that has loaded.
    fn can_reload(&self) -> bool {
        match self {
            Self::List(list) => list.is_loaded(),
            Self::Shorts(page, _) => page.is_loaded(),
            _ => false,
        }
    }

    /// Whether the field for searching is always above it.
    fn has_search(&self) -> bool {
        matches!(self, Self::List(list)
            if !matches!(list.what(), What::Creator { .. } | What::Niche { .. }))
    }
}

/// A page that the menu opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Home,
    Shorts,
    Subscriptions,
    Playlists,
    History,
    Downloads,
    Settings,
}

#[derive(Debug, Clone)]
enum Message {
    Typed(String),
    Submit,
    Search(String),
    /// The site, ID and name of a creator.
    Creator(String, String, String),
    /// The site, ID and name of a niche.
    Niche(String, String, String),
    /// Opens the page to find niches.
    FindNiches,
    Niches(niches::Message),
    /// The site that knows the address that was typed, and what is there.
    Found(Option<(String, Link)>),
    Go(Place),
    /// Searches with other filters, and perhaps only one site.
    Filter(Search, Option<String>),
    /// Goes to the field for searching.
    OpenSearch,
    Back,
    Scrolled(f32),
    Page(u64, String, Result<VideoPage, Arc<CallError>>),
    More(u64),
    /// Asks the sites again for the list that is visible.
    Refresh,
    Retry(u64, String),
    /// Shows the videos too that a list hides because they were made with AI.
    ShowAi(u64),
    /// Says whether everything of a creator was made with AI.
    MarkAiCreator(SiteCreator, bool),
    Shown(Arc<SiteVideo>),
    Hidden,
    /// The mouse is over a card with a preview.
    Enter(Arc<SiteVideo>),
    Leave(Arc<SiteVideo>),
    /// It has been there for a while.
    Preview(Arc<SiteVideo>),
    PreviewEvent(preview::Event),
    Picture(String, Option<image::Handle>),
    /// The site and address of a creator's picture that is visible.
    Avatar(String, String),
    /// Another list on the start page.
    Home(HomeSection),
    /// Opens the settings of a site, which have its login.
    LogIn(String),
    /// What a site says about a creator.
    About(u64, Result<Box<Creator>, Arc<CallError>>),
    /// What a site says about a niche.
    AboutNiche(u64, Result<Box<Niche>, Arc<CallError>>),
    /// Follows a niche, or stops that.
    FollowNiche(SiteNiche, bool),
    /// Follows a creator, or stops that.
    Subscribe(SiteCreator, bool),
    /// Whether the site took that.
    ToldSubscription(String, Result<(), Arc<CallError>>),
    Open(Arc<SiteVideo>),
    /// Opens the ordinary page of a short.
    OpenShort(Arc<SiteVideo>),
    /// Plays the playlist that is open.
    /// The videos of the playlist that is visible.
    DownloadAll,
    PlayAll {
        shuffled: bool,
    },
    /// Plays the next video of it.
    Next,
    Details(u64, Result<Arc<Video>, Arc<CallError>>),
    /// The site took a like for the video of this page, or took it back, or not.
    Liked(u64, bool, Result<(), Arc<CallError>>),
    Comments(u64, Result<CommentPage, Arc<CallError>>),
    Reload,
    /// Back to the top of the page.
    ScrollUp,
    /// Opens the page of the video in the corner.
    ShowPlaying,
    StopPlaying,
    Copy(String),
    Watch(watch::Message),
    Subscriptions(subscriptions::Message),
    Playlists(playlists::Message),
    History(history::Message),
    Shorts(shorts::Message),
    Downloads(downloads::Message),
    /// Something about the downloads changed.
    DownloadsChanged,
    PluginsChanged,
    /// The window is there, and with it the connection to the desktop.
    Opened,
    ColorSupport(Option<ColorSupport>),
    /// Only so that the settings are drawn again.
    PowerChanged,
    Settings(settings::Message),
    Accounts(accounts::Message),
    Plugins(plugins::Message),
    Site(site::Message),
    Favourites,
    Welcome(welcome::Message),
    Lock(lock::Message),
    /// Whether the window is in use.
    Focused(bool),
    /// Locks if the window was not in use for long enough.
    CheckAway,
    /// Looks for new videos of the creators that someone follows.
    Check,
    Checked(Arc<Checked>),
    /// Goes incognito, or leaves that.
    ToggleIncognito,
    Fullscreen,
    Key(keyboard::Event),
}

impl App {
    fn new(core: Core, words: &str, colors: colors::FindOut) -> (Self, Task<Message>) {
        let failed = core.failed().iter();
        let failed = failed
            .map(|(file, error)| l10n().file_fails(file.display().to_string(), error.to_string()));
        let library = core.library();
        if library.settings().starts_incognito() {
            watch::log_problem(library.set_incognito(true));
        }
        let settings = library.settings();
        let mut app = Self {
            notices: failed.collect(),
            names: names(&core).collect(),
            plugins: Plugins::new(&core),
            core,
            typed: String::new(),
            pages: vec![],
            next_id: 0,
            left: None,
            pictures: Pictures::default(),
            accounts: Accounts::default(),
            options: site::Options::default(),
            sound: Sound { volume: settings.volume, muted: settings.muted },
            shorts_muted: settings.shorts_muted,
            fullscreen: false,
            searching: false,
            queue: VecDeque::new(),
            new: 0,
            welcome: None,
            lock: None,
            away: None,
            find_colors: colors,
            colors: None,
        };
        app.read_library();
        let start = if settings.wants_welcome() {
            app.welcome = Some(words.into());
            Task::none()
        } else {
            app.start(words.into())
        };
        let lock = app.lock();
        // For as long as the app runs.
        let changes = futures::stream::unfold(app.core.download_changes(), |mut changes| async {
            changes.next().await;
            Some((Message::DownloadsChanged, changes))
        });
        let plugins = futures::stream::unfold(app.core.plugin_changes(), |mut changes| async {
            changes.next().await;
            Some((Message::PluginsChanged, changes))
        });
        let power = iced::stream::channel(1, |mut messages: Sender<Message>| async move {
            // If the app is busy, one message is enough.
            power::follow(|| drop(messages.try_send(Message::PowerChanged))).await;
        });
        let changes =
            Task::batch([Task::stream(changes), Task::stream(plugins), Task::stream(power)]);
        (app, Task::batch([start, lock, changes]))
    }

    /// Opens the first page, and starts everything that uses the network.
    fn start(&mut self, words: String) -> Task<Message> {
        let page = if words.is_empty() { self.home() } else { self.search(words) };
        let check = self.check(CHECK);
        // For as long as the app runs.
        let run = Task::future(self.core.run_downloads()).discard();
        let updates = Task::future(self.core.run_plugin_updates()).discard();
        Task::batch([page, check, run, updates])
    }

    fn update_welcome(&mut self, message: welcome::Message) -> Task<Message> {
        let library = self.core.library();
        match message {
            welcome::Message::Site(site, on) => {
                watch::log_problem(library.change_settings(|now| {
                    settings::toggle(&mut now.sites_off, &site, !on);
                }));
            }
            welcome::Message::GoOn => {
                // A second click can come before the page is gone.
                if let Some(words) = self.welcome.take() {
                    let change = library.change_settings(|now| now.set_wants_welcome(false));
                    watch::log_problem(change);
                    return self.start(words);
                }
            }
            welcome::Message::Leave => return iced::exit(),
        }
        Task::none()
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The page of the video that is visible or in the corner.
    fn playing(&self) -> Option<&Watch> {
        match self.pages.last() {
            Some(Page::Watch(watch, _)) => Some(watch),
            Some(Page::Shorts(page, _)) => page.watch.as_deref(),
            _ => self.in_corner(),
        }
    }

    fn in_corner(&self) -> Option<&Watch> {
        if let Some(Page::Watch(..) | Page::Shorts(..)) = self.pages.last() {
            return None;
        }
        let behind = self.pages.iter().filter_map(|page| match page {
            Page::Watch(watch, _) if watch.player.is_some() => Some(&**watch),
            _ => None,
        });
        self.left.iter().map(|(watch, _)| &**watch).chain(behind).next()
    }

    fn playing_mut(&mut self) -> Option<&mut Watch> {
        let id = self.playing()?.id;
        self.watch_with(id)
    }

    /// Every page of a video, also the closed one that goes on in the corner.
    fn watches(&mut self) -> impl Iterator<Item = &mut Watch> {
        let pages = self.pages.iter_mut().filter_map(|page| match page {
            Page::Watch(watch, _) => Some(&mut **watch),
            Page::Shorts(page, _) => page.watch.as_deref_mut(),
            _ => None,
        });
        pages.chain(self.left.iter_mut().map(|(watch, _)| &mut **watch))
    }

    fn watch_with(&mut self, id: u64) -> Option<&mut Watch> {
        self.watches().find(|watch| watch.id == id)
    }

    fn stop_playing(&mut self) {
        self.watches().for_each(Watch::stop);
        self.left = None;
    }

    /// Closes all pages, but the video goes on in the corner.
    fn close_pages(&mut self) {
        for page in self.pages.drain(..) {
            if let Page::Watch(mut watch, video) = page {
                if watch.is_playing() {
                    watch.menu_open = false;
                    self.left = Some((watch, video));
                } else {
                    watch.stop();
                }
            }
        }
    }

    /// Opens the page of the video in the corner again, on top of the others.
    fn show_playing(&mut self) -> Task<Message> {
        let Some(id) = self.in_corner().map(|watch| watch.id) else { return Task::none() };
        let page = match self.left.take() {
            Some((watch, video)) => Page::Watch(watch, video),
            None => {
                let is_it = |page: &Page| matches!(page, Page::Watch(watch, _) if watch.id == id);
                let Some(index) = self.pages.iter().position(is_it) else { return Task::none() };
                self.pages.remove(index)
            }
        };
        let show = self.push(page);
        self.refresh();
        if let Some(Page::Watch(watch, _)) = self.pages.last_mut() {
            watch.scroll = 0.0;
        }
        show
    }

    /// Shows a new page. The one before stays behind it, and its video goes on in the corner.
    fn push(&mut self, page: Page) -> Task<Message> {
        if let Some(Page::Watch(watch, _)) = self.pages.last_mut() {
            watch.menu_open = false;
            if !watch.is_playing() {
                watch.stop();
            }
        }
        // Shorts never go on in the corner.
        if let Some(Page::Shorts(page, _)) = self.pages.last_mut() {
            page.stop();
        }
        if !self.pages.is_empty() {
            self.notices.clear();
        }
        self.searching = false;
        self.pictures.preview = None;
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
        let (list, load) = List::new(self.id(), what, None, &self.core);
        Task::batch([self.push(Page::List(Box::new(list))), load])
    }

    /// The start page, with the list that it showed last.
    fn home(&mut self) -> Task<Message> {
        let section = self.core.library().settings().home;
        self.list(What::Home(section))
    }

    fn search(&mut self, words: String) -> Task<Message> {
        self.typed.clone_from(&words);
        if words.contains("://") {
            if self.pages.is_empty() {
                // Something has to be behind the video.
                return Task::batch([self.home(), Task::done(Message::Search(words))]);
            }
            return Task::perform(self.core.find(words), |found| {
                Message::Found(found.unwrap_or_default())
            });
        }
        self.list(What::Search(Search::new(words)))
    }

    /// Searches for what was typed. The filters of the search before stay.
    fn submit(&mut self) -> Task<Message> {
        let words = self.typed.trim().to_owned();
        if words.is_empty() {
            return Task::none();
        }
        if let Some(Page::List(list)) = self.pages.last()
            && let What::Search(search) = list.what()
            && !words.contains("://")
        {
            let (search, site) = (Search { words, ..search.clone() }, list.site().cloned());
            let (list, load) = List::new(self.id(), What::Search(search), site, &self.core);
            return Task::batch([self.push(Page::List(Box::new(list))), load]);
        }
        self.search(words)
    }

    fn open(
        &mut self,
        site: (String, String),
        video: String,
        item: Option<curiosa_core::types::VideoItem>,
    ) -> Task<Message> {
        let (mut watch, load) = Watch::new(self.id(), site, &video, item, &self.core);
        self.stop_playing();
        watch.has_next = !self.queue.is_empty();
        watch.play_file(self.sound);
        Task::batch([self.push(Page::Watch(Box::new(watch), video)), load])
    }

    fn open_card(&mut self, card: &SiteVideo) -> Task<Message> {
        let site = self.named(card.site.clone());
        self.open(site, card.item.id.clone(), Some(card.item.clone()))
    }

    /// The ordinary page of a short, with everything that the site says about it.
    /// Opens the ordinary page of a short, which goes on from `position`.
    fn open_short(&mut self, card: &SiteVideo, position: Duration) -> Task<Message> {
        let (id, name) = (self.id(), self.core.site_name(&card.site));
        let (mut watch, load) = Watch::page_of_short(id, name, card, position, &self.core);
        self.queue.clear();
        self.stop_playing();
        watch.play_file(self.sound);
        Task::batch([self.push(Page::Watch(Box::new(watch), card.item.id.clone())), load])
    }

    fn open_shorts(&mut self) -> Task<Message> {
        self.stop_playing();
        self.queue.clear();
        let page = Page::Shorts(Box::new(shorts::Page::new(self.id(), &self.core)), 0.0);
        let task = self.push(page);
        Task::batch([task, self.go_on_with_shorts()])
    }

    /// Loads and plays what the page with shorts needs now, if it is visible.
    fn go_on_with_shorts(&mut self) -> Task<Message> {
        let (id, sound, core) = (self.id(), self.sound(true), self.core.clone());
        match self.pages.last_mut() {
            Some(Page::Shorts(page, _)) if self.lock.is_none() => page.go_on(id, sound, &core),
            _ => Task::none(),
        }
    }

    fn shorts(&mut self, message: shorts::Message) -> Task<Message> {
        let core = self.core.clone();
        let open = matches!(message, shorts::Message::Open);
        let pages = self.pages.iter_mut();
        let mut pages = pages.filter_map(|page| match page {
            Page::Shorts(page, _) => Some(page),
            _ => None,
        });
        let Some(page) = pages.next_back() else { return Task::none() };
        if open {
            let current = page.current().cloned();
            let position = page.position();
            return current.map_or_else(Task::none, |current| self.open_short(&current, position));
        }
        let task = page.update(message, &core);
        Task::batch([task, self.go_on_with_shorts()])
    }

    /// Shorts have their own switch for the sound, but the same volume.
    fn sound(&self, short: bool) -> Sound {
        if short { Sound { muted: self.shorts_muted, ..self.sound } } else { self.sound }
    }

    /// Plays the next video of the queue in place of this one.
    fn next(&mut self) -> Task<Message> {
        let in_corner = self.in_corner().is_some();
        let Some(card) = self.queue.pop_front() else { return Task::none() };
        if in_corner {
            self.stop_playing();
            let site = self.named(card.site.clone());
            let (id, item) = (self.id(), Some(card.item.clone()));
            let (mut watch, load) = Watch::new(id, site, &card.item.id, item, &self.core);
            watch.has_next = !self.queue.is_empty();
            watch.play_file(self.sound);
            self.left = Some((Box::new(watch), card.item.id.clone()));
            return load;
        }
        if matches!(self.pages.last(), Some(Page::Watch(..))) {
            self.stop_playing();
            self.pages.pop();
        }
        self.open_card(&card)
    }

    fn go(&mut self, place: Place) -> Task<Message> {
        let library = self.core.library();
        let page = match place {
            Place::Home => {
                self.typed.clear();
                self.close_pages();
                return self.home();
            }
            _ if self.pages.last().and_then(Page::place) == Some(place) => {
                return self.scroll(0.0);
            }
            Place::Shorts => return self.open_shorts(),
            Place::Subscriptions => Page::Subscriptions(Box::default()),
            Place::Playlists => Page::Playlists(Box::new(Playlists::new(library))),
            Place::History => Page::History(Box::default()),
            Place::Downloads => Page::Downloads(Box::default()),
            Place::Settings => Page::Settings(Box::default()),
        };
        let task = self.push(page);
        self.refresh();
        if place == Place::Subscriptions {
            self.show_breaks();
        }
        let check =
            if place == Place::Subscriptions { self.check(CHECK_NOW) } else { Task::none() };
        Task::batch([task, check])
    }

    /// Lets the visible page read the library again.
    fn refresh(&mut self) {
        self.read_library();
        let library = self.core.library();
        match self.pages.last_mut() {
            Some(Page::List(list)) => list.refresh(library),
            Some(Page::Watch(watch, _)) => watch.refresh(&self.core),
            Some(Page::Subscriptions(page)) => page.refresh(&self.core),
            Some(Page::Niches(page)) => page.refresh(library),
            Some(Page::Playlists(page)) => page.refresh(library),
            Some(Page::History(page)) => page.refresh(library),
            Some(Page::Downloads(page)) => page.refresh(&self.core),
            Some(Page::Shorts(page, _)) => page.refresh(&self.core),
            Some(Page::Settings(_)) | None => {}
        }
    }

    /// Reads what several pages show: the number of new videos, and what was watched.
    fn read_library(&mut self) {
        self.pictures.seen = watch::log_problem(self.core.library().seen()).unwrap_or_default();
        let subscriptions = watch::log_problem(self.core.followed_creators());
        self.new = subscriptions.iter().flatten().map(|creator| creator.new).sum();
    }

    /// Looks for new videos of the creators that were not checked for this long.
    fn check(&self, age: Duration) -> Task<Message> {
        // Not while incognito.
        let Ok(check) = self.core.check_subscriptions(age) else { return Task::none() };
        Task::run(check, |checked| Message::Checked(Arc::new(checked)))
    }

    fn toggle_incognito(&mut self) -> Task<Message> {
        let library = self.core.library().clone();
        let incognito = library.incognito();
        if incognito {
            // Before it remembers again, so that nothing of this is left.
            self.pages.clear();
            self.left = None;
            self.queue.clear();
            self.pictures = Pictures::default();
            self.typed.clear();
        }
        watch::log_problem(library.set_incognito(!incognito));
        let settings = library.settings();
        self.sound = Sound { volume: settings.volume, muted: settings.muted };
        self.shorts_muted = settings.shorts_muted;
        self.refresh();
        if incognito { self.home() } else { Task::none() }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Typed(words) => self.typed = words,
            Message::Submit => return self.submit(),
            Message::Search(words) => return self.search(words),
            Message::Creator(site, id, name) => {
                return self.list(What::Creator { site, id, name });
            }
            Message::Niche(site, id, name) => return self.list(What::Niche { site, id, name }),
            Message::Found(Some((site, Link::Niche(id)))) => {
                return self.list(What::Niche { site, name: id.clone(), id });
            }
            Message::FindNiches => {
                let core = self.core.clone();
                let (page, load) = niches::Page::new(self.id(), &core);
                let page = self.push(Page::Niches(Box::new(page)));
                let load = load.map(Message::Niches);
                return Task::batch([page.chain(operation::focus(niches::SEARCH)), load]);
            }
            Message::Niches(message) => {
                let core = self.core.clone();
                let mut pages = self.pages.iter_mut();
                let page = pages.find_map(|page| match page {
                    Page::Niches(page) if message.is_for(page.id) => Some(page),
                    _ => None,
                });
                let load = page.map_or_else(Task::none, |page| page.update(message, &core));
                return load.map(Message::Niches);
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
                self.notices = vec![l10n().address_unknown()];
            }
            Message::Go(place) => return self.go(place),
            Message::Filter(search, site) => {
                self.pages.pop();
                let (list, load) = List::new(self.id(), What::Search(search), site, &self.core);
                return Task::batch([self.push(Page::List(Box::new(list))), load]);
            }
            Message::Home(section) => {
                let library = self.core.library();
                watch::log_problem(library.change_settings(|settings| settings.home = section));
                self.pages.pop();
                return self.home();
            }
            Message::LogIn(site) => {
                let open = Message::Settings(settings::Message::Open(Some(site)));
                return Task::batch([self.go(Place::Settings), Task::done(open)]);
            }
            Message::OpenSearch => {
                self.searching = true;
                return Task::batch([operation::focus(SEARCH), operation::select_all(SEARCH)]);
            }
            Message::Back if self.lock.is_some() || self.welcome.is_some() => {}
            Message::Back => return self.back(),
            Message::Scrolled(y) => {
                if let Some(page) = self.pages.last_mut() {
                    *page.scroll() = y;
                }
            }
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
            Message::Refresh => return self.reload_list(),
            Message::Retry(id, site) => {
                let core = self.core.clone();
                if let Some(list) = self.list_with(id) {
                    return list.retry(&site, &core);
                }
            }
            Message::ShowAi(id) => {
                if let Some(list) = self.list_with(id) {
                    list.show_ai();
                }
            }
            Message::MarkAiCreator(creator, ai) => {
                watch::log_problem(self.core.library().mark_ai_creator(&creator, ai));
                self.refresh();
                if let Some(Page::Watch(watch, _)) = self.pages.last_mut() {
                    return watch.start(self.sound, &self.core);
                }
            }
            Message::Shown(card) => {
                if let Some(Page::List(list)) = self.pages.last_mut() {
                    list.shown(&card);
                }
                if let Some(url) = card.item.thumbnail.clone() {
                    let core = &self.core;
                    let load = self.pictures.load(&card.site, url, || core.thumbnail(&card));
                    return load.map(|(url, handle)| Message::Picture(url, handle));
                }
            }
            Message::Avatar(site, url) => return self.avatar(&site, url),
            Message::About(id, result) => {
                let core = self.core.clone();
                if let Some(list) = self.list_with(id) {
                    let avatar = list.about(result, core.library());
                    return avatar.map_or_else(Task::none, |(site, url)| self.avatar(&site, url));
                }
            }
            Message::AboutNiche(id, result) => {
                let picture = self.list_with(id).and_then(|list| list.about_niche(result));
                return picture.map_or_else(Task::none, |(site, url)| self.avatar(&site, url));
            }
            Message::FollowNiche(niche, follow) => {
                let answer = self.core.follow_niche(&niche, follow);
                let told = tell(answer, niche.site);
                self.refresh();
                return told;
            }
            Message::Subscribe(creator, follow) => {
                let told = tell(self.core.subscribe(&creator, follow), creator.site);
                self.refresh();
                // Only what appears after the first check is new.
                let check = if follow { self.check(CHECK) } else { Task::none() };
                return Task::batch([told, check]);
            }
            Message::ToldSubscription(_, Ok(())) => {}
            Message::ToldSubscription(site, Err(error)) => {
                let name = self.core.site_name(&site);
                self.notices = vec![words::not_told_subscription(&name, &error)];
            }
            Message::Hidden => {}
            Message::Enter(card) => {
                let (preview, wait) = Preview::enter(card);
                self.pictures.preview = Some(preview);
                return wait;
            }
            // Perhaps the mouse is over another one already.
            Message::Leave(card) => {
                self.pictures.preview.take_if(|preview| preview.is_of(&card));
            }
            Message::Preview(card) => {
                if let Some(preview) = &mut self.pictures.preview
                    && preview.is_of(&card)
                {
                    return preview.start(&self.core).map(Message::PreviewEvent);
                }
            }
            Message::PreviewEvent(event) => {
                if let Some(preview) = &mut self.pictures.preview {
                    preview.update(event);
                }
            }
            Message::Picture(url, handle) => self.pictures.loaded(&url, handle),
            Message::Open(card) => {
                self.queue.clear();
                return self.open_card(&card);
            }
            Message::OpenShort(card) => return self.open_short(&card, Duration::ZERO),
            Message::PlayAll { shuffled } => {
                if let Some(Page::Playlists(page)) = self.pages.last_mut() {
                    let mut videos = page.videos(self.core.library());
                    if shuffled {
                        fastrand::shuffle(&mut videos);
                    }
                    self.queue = videos.into();
                    return self.next();
                }
            }
            Message::DownloadAll => {
                if let Some(Page::Playlists(page)) = self.pages.last_mut() {
                    let folder = downloads::usual_folder();
                    // The first one also comes first in the queue.
                    for video in page.videos(self.core.library()) {
                        watch::log_problem(self.core.download(&video, &folder));
                    }
                }
                return self.go(Place::Downloads);
            }
            Message::Next => return self.next(),
            Message::Details(id, result) => {
                let (sound, core) = (self.sound, self.core.clone());
                let playing = self.playing().map(|watch| watch.id);
                // One behind another page is loaded again when it is visible again.
                if playing == Some(id)
                    && let Some(watch) = self.playing_mut()
                {
                    return watch.loaded(result, sound, &core);
                }
            }
            Message::Liked(id, like, Err(error)) => {
                if let Some(watch) = self.watch_with(id) {
                    self.notices = vec![watch.not_liked(like, &error)];
                }
            }
            Message::Liked(_, _, Ok(())) => {}
            Message::Comments(id, result) => {
                if let Some(watch) = self.watch_with(id) {
                    watch.discussion.loaded(result);
                }
            }
            Message::Reload => return self.reload(),
            Message::ShowPlaying => return self.show_playing(),
            Message::StopPlaying => {
                self.stop_playing();
                self.queue.clear();
            }
            Message::ScrollUp => return self.scroll(0.0),
            Message::Copy(url) => return clipboard::write(url),
            Message::Watch(message) => return self.watch(message),
            Message::Subscriptions(message) => {
                if let Some(Page::Subscriptions(page)) = self.pages.last_mut() {
                    page.update(message, &self.core);
                    self.read_library();
                }
            }
            Message::Playlists(message) => {
                if let Some(Page::Playlists(page)) = self.pages.last_mut() {
                    let naming = matches!(message, playlists::Message::Name(_));
                    page.update(message, self.core.library());
                    if naming {
                        return operation::focus(playlists::NAME);
                    }
                }
            }
            Message::History(message) => {
                if let Some(Page::History(page)) = self.pages.last_mut() {
                    page.update(message, self.core.library());
                    self.read_library();
                }
            }
            Message::Shorts(message) => return self.shorts(message),
            Message::Downloads(message) => {
                if let Some(Page::Downloads(page)) = self.pages.last_mut() {
                    page.update(message, &self.core);
                }
            }
            // The sites can be others now, and everything that is drawn asks for them each time.
            Message::PluginsChanged => {
                self.names.extend(names(&self.core));
                self.plugins.refresh(&self.core);
                if let Some(Page::Settings(page)) = self.pages.last_mut() {
                    page.site.take_if(|site| !self.plugins.has(site));
                }
            }
            Message::DownloadsChanged => match self.pages.last_mut() {
                Some(Page::Downloads(page)) => page.refresh(&self.core),
                Some(Page::Watch(watch, _)) => watch.refresh_download(&self.core),
                Some(Page::Shorts(page, _)) => {
                    if let Some(watch) = &mut page.watch {
                        watch.refresh_download(&self.core);
                    }
                }
                _ => {}
            },
            Message::Settings(message) => {
                if let Some(Page::Settings(page)) = self.pages.last_mut() {
                    let task = page.update(message, self.core.library());
                    self.read_library();
                    return task;
                }
            }
            Message::Accounts(message) => {
                let (task, changed) = self.accounts.update(message, &self.core);
                self.read_library();
                return if changed { Task::batch([task, self.start_again()]) } else { task };
            }
            Message::Plugins(message) => {
                let (task, changed) = self.plugins.update(message, &self.core);
                return if changed { Task::batch([task, self.start_again()]) } else { task };
            }
            Message::Site(message) => {
                if self.options.update(message, &self.core) {
                    return self.start_again();
                }
            }
            Message::Favourites => return self.list(What::Favourites),
            Message::Welcome(message) => return self.update_welcome(message),
            Message::Lock(message) => return self.update_lock(message),
            Message::Focused(focused) => {
                let task = if focused { self.check_away() } else { Task::none() };
                self.away = (!focused).then(SystemTime::now);
                return task;
            }
            Message::CheckAway => return self.check_away(),
            Message::Opened => return colors::find_out(self.find_colors),
            Message::ColorSupport(support) => self.colors = support,
            Message::PowerChanged => {}
            Message::Check if self.welcome.is_some() => {}
            Message::Check => return self.check(CHECK),
            Message::Checked(checked) => self.checked(&checked),
            Message::ToggleIncognito => return self.toggle_incognito(),
            Message::Fullscreen => return self.set_fullscreen(!self.fullscreen),
            Message::Key(event) => return self.key(event),
        }
        Task::none()
    }

    /// Hides everything, if there is a password.
    fn lock(&mut self) -> Task<Message> {
        if self.lock.is_some() || !lock::is_set(self.core.library()) {
            return Task::none();
        }
        if let Some(watch) = self.playing() {
            watch.pause();
        }
        self.pictures.preview = None;
        self.lock = Some(Lock::default());
        operation::focus(lock::PASSWORD)
    }

    fn update_lock(&mut self, message: lock::Message) -> Task<Message> {
        let Some(lock) = &mut self.lock else { return Task::none() };
        match message {
            lock::Message::Typed(words) => lock.typed(words),
            lock::Message::Submit => return lock.submit(self.core.library()),
            lock::Message::Checked(false) => lock.failed(),
            lock::Message::Checked(true) => {
                self.lock = None;
                let y = self.pages.last_mut().map_or(0.0, |page| *page.scroll());
                // The page was gone in the meantime.
                return Task::batch([self.scroll(y), self.go_on_with_shorts()]);
            }
        }
        Task::none()
    }

    fn check_away(&mut self) -> Task<Message> {
        let away = self.away.and_then(|since| since.elapsed().ok());
        // Someone can watch a video next to other windows.
        let playing = self.playing().is_some_and(Watch::is_playing);
        let long = away.is_some_and(|away| away >= AWAY);
        if long && !playing && lock::locks_away(self.core.library()) {
            return self.lock();
        }
        Task::none()
    }

    /// Loads the picture of a creator.
    fn avatar(&mut self, site: &str, url: String) -> Task<Message> {
        let core = &self.core;
        let load = self.pictures.load(site, url.clone(), || core.image(site, url));
        load.map(|(url, handle)| Message::Picture(url, handle))
    }

    /// Shows what a check of a creator or site found.
    fn checked(&mut self, checked: &Checked) {
        let Checked { site, what: looked_at, result } = checked;
        match result {
            Ok(0) => {}
            Ok(new) => {
                log::info!("{site}: {new} {}", looked_at.finds());
                match self.pages.last_mut() {
                    // Its lists can have some of them.
                    _ if *looked_at == Look::AiVideos => self.refresh(),
                    Some(Page::Subscriptions(_)) => self.refresh(),
                    _ => self.read_library(),
                }
            }
            Err(error) => {
                let why = words::not_checked(&self.core.site_name(site), looked_at, error);
                log::info!("{site}: could not check {}: {error}", looked_at.name());
                let about_new = *looked_at != Look::AiVideos;
                if about_new && matches!(self.pages.last(), Some(Page::Subscriptions(_))) {
                    self.notices = vec![why];
                    self.show_breaks();
                }
            }
        }
    }

    /// Says which sites are not checked for now.
    fn show_breaks(&mut self) {
        self.notices.extend(words::breaks(&self.core));
    }

    /// The ID of a site with its name.
    fn named(&self, site: String) -> (String, String) {
        let name = self.core.site_name(&site);
        (site, name)
    }

    /// Lets the player do something, and remembers the volume.
    fn watch(&mut self, message: watch::Message) -> Task<Message> {
        let core = self.core.clone();
        let short = self.playing().is_some_and(|watch| watch.is_short);
        let mut sound = self.sound(short);
        let Some(watch) = self.playing_mut() else { return Task::none() };
        let save = matches!(message, watch::Message::Volume(_) | watch::Message::ToggleMute);
        let ended = matches!(message, watch::Message::Video(Event::State(State::Ended)));
        let seen = watch.playback.is_watched();
        let task = watch.update(message, &mut sound, &core);
        let newly_seen = watch.playback.is_watched() && !seen;
        if short {
            self.shorts_muted = sound.muted;
            self.sound.volume = sound.volume;
        } else {
            self.sound = sound;
        }
        if newly_seen {
            self.read_library();
        }
        if save {
            let (Sound { volume, muted }, shorts_muted) = (self.sound, self.shorts_muted);
            let result = self.core.library().change_settings(|settings| {
                settings.volume = volume;
                settings.muted = muted;
                settings.shorts_muted = shorts_muted;
            });
            if let Err(error) = result {
                log::warn!("{error}");
            }
        }
        if ended && !self.queue.is_empty() {
            return self.next();
        }
        task
    }

    /// Loads the start page again behind the settings, and forgets the other pages, because the sites
    /// show something else after logging in or out.
    fn start_again(&mut self) -> Task<Message> {
        let settings = self.pages.pop_if(|page| matches!(page, Page::Settings(_)));
        // Someone already looks at something else, and that has just been loaded.
        let Some(settings) = settings else { return Task::none() };
        self.typed.clear();
        self.close_pages();
        let home = self.home();
        self.pages.push(settings);
        home
    }

    fn list_with(&mut self, id: u64) -> Option<&mut List> {
        self.pages.iter_mut().find_map(|page| match page {
            Page::List(list) if list.id == id => Some(&mut **list),
            _ => None,
        })
    }

    fn back(&mut self) -> Task<Message> {
        if let Some(Page::Settings(page)) = self.pages.last_mut()
            && page.has_page_open()
        {
            return page.update(settings::Message::Open(None), self.core.library());
        }
        if self.pages.len() < 2 {
            return Task::none();
        }
        if let Some(Page::Watch(mut watch, video)) = self.pages.pop() {
            // The video of the page below would play instead.
            let below = self.pages.last();
            if watch.is_playing() && !matches!(below, Some(Page::Watch(..) | Page::Shorts(..))) {
                watch.menu_open = false;
                self.left = Some((watch, video));
            } else {
                watch.stop();
                self.queue.clear();
            }
        }
        self.searching = false;
        self.pictures.preview = None;
        self.notices.clear();
        let window = if self.fullscreen { self.set_fullscreen(false) } else { Task::none() };
        if let Some(Page::List(list)) = self.pages.last() {
            self.typed = match list.what() {
                What::Search(search) => search.words.clone(),
                _ => String::new(),
            };
        }
        self.refresh();
        let y = self.pages.last_mut().map_or(0.0, |page| *page.scroll());
        let reload = match self.pages.last() {
            // It went on in the corner.
            Some(Page::Watch(watch, _)) if watch.player.is_some() => Task::none(),
            Some(Page::Watch(..)) => {
                self.stop_playing();
                self.reload()
            }
            Some(Page::Shorts(..)) => {
                self.stop_playing();
                if let Some(Page::Shorts(page, _)) = self.pages.last_mut() {
                    page.resume();
                }
                self.go_on_with_shorts()
            }
            _ => Task::none(),
        };
        Task::batch([window, self.scroll(y), reload])
    }

    /// Loads the visible video again. Lists stay as they are.
    fn reload(&mut self) -> Task<Message> {
        match self.pages.last_mut() {
            Some(Page::Watch(watch, video)) => watch.reload(video, self.sound, &self.core),
            Some(Page::Shorts(page, _)) => {
                page.retry();
                self.go_on_with_shorts()
            }
            _ => Task::none(),
        }
    }

    /// Loads the visible list from the sites, instead of what they answered before.
    fn reload_list(&mut self) -> Task<Message> {
        let id = self.id();
        if let Some(Page::Shorts(page, _)) = self.pages.last_mut().filter(|page| page.can_reload())
        {
            **page = shorts::Page::new(id, &self.core);
            return self.go_on_with_shorts();
        }
        // Not while it loads, because each time costs the sites something.
        let Some(Page::List(list)) = self.pages.last_mut().filter(|page| page.can_reload()) else {
            return Task::none();
        };
        let (what, site) = (list.what().clone(), list.site().cloned());
        self.core.ask_again(&what);
        let (new, load) = List::new(id, what, site, &self.core);
        **list = new;
        self.pictures.preview = None;
        Task::batch([self.scroll(0.0), load])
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
        if self.lock.is_some() {
            return Task::none();
        }
        if self.welcome.is_some() {
            if key == Key::Named(Named::Tab) {
                return reach::go(modifiers.shift());
            }
            return Task::none();
        }
        if modifiers.alt() && key == Key::Named(Named::ArrowLeft) {
            return self.back();
        }
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return Task::none();
        }
        if key == Key::Named(Named::Tab) {
            return reach::go(modifiers.shift());
        }
        if key == Key::Named(Named::Escape) {
            if matches!(self.pages.last(), Some(Page::Settings(_))) && self.plugins.cancel() {
                return Task::none();
            }
            if self.in_corner().is_none() && self.playing().is_some_and(|watch| watch.menu_open) {
                return self.watch(watch::Message::ToggleMenu);
            }
            if self.fullscreen {
                return self.set_fullscreen(false);
            }
            if self.searching {
                self.searching = false;
                return operate(unfocus());
            }
            return self.back();
        }
        if key.as_ref() == Key::Character("/") && !self.fullscreen {
            return self.update(Message::OpenSearch);
        }
        match key.as_ref() {
            Key::Character("i") => return self.toggle_incognito(),
            Key::Character("l") => return self.lock(),
            Key::Character("n") => return self.next(),
            Key::Character("r") if !self.fullscreen => return self.reload_list(),
            Key::Character("s") => {
                if let Some(Page::List(list)) = self.pages.last()
                    && let Some((niche, followed)) = list.niche().cloned()
                {
                    return self.update(Message::FollowNiche(niche, !followed));
                }
                let creator = match self.pages.last() {
                    Some(Page::List(list)) => {
                        list.creator().map(|(creator, subscribed)| (creator.clone(), subscribed))
                    }
                    Some(Page::Watch(..) | Page::Shorts(..)) => self.playing().and_then(|watch| {
                        watch.creator().map(|creator| (creator, watch.subscribed))
                    }),
                    _ => None,
                };
                return creator.map_or_else(Task::none, |(creator, subscribed)| {
                    self.update(Message::Subscribe(creator, !subscribed))
                });
            }
            Key::Character("?") if !self.fullscreen => {
                let task = self.go(Place::Settings);
                if let Some(Page::Settings(page)) = self.pages.last_mut() {
                    let keys = settings::Message::Tab(settings::Tab::Keys);
                    return Task::batch([task, page.update(keys, self.core.library())]);
                }
                return task;
            }
            _ => {}
        }
        if let Some(Page::Shorts(..)) = self.pages.last() {
            let forward = match key.as_ref() {
                Key::Named(Named::ArrowUp | Named::PageUp) => Some(false),
                Key::Named(Named::ArrowDown | Named::PageDown) => Some(true),
                _ => None,
            };
            if let Some(forward) = forward {
                return self.shorts(shorts::Message::Go(forward));
            }
        }
        let volume = self.sound.volume;
        let in_corner = self.in_corner().is_some();
        let message = match key.as_ref() {
            Key::Named(Named::Space) | Key::Character("k") => watch::Message::TogglePlay,
            Key::Named(Named::ArrowLeft) => watch::Message::Skip(-10.0),
            Key::Named(Named::ArrowRight) => watch::Message::Skip(10.0),
            Key::Named(Named::ArrowUp) => watch::Message::Volume(volume + 0.05),
            Key::Named(Named::ArrowDown) => watch::Message::Volume(volume - 0.05),
            Key::Character("m") => watch::Message::ToggleMute,
            Key::Character("f") => {
                let show = self.show_playing();
                return Task::batch([show, self.set_fullscreen(!self.fullscreen)]);
            }
            Key::Character("<") => watch::Message::ChangeSpeed(-1),
            Key::Character(">") => watch::Message::ChangeSpeed(1),
            Key::Character("c") => watch::Message::ToggleSubtitles,
            // These show something on the page of the video.
            Key::Character("q" | "p" | "d") if in_corner => return Task::none(),
            Key::Character("q") => watch::Message::ToggleMenu,
            Key::Character("p") => watch::Message::TogglePlaylists,
            Key::Character("d") => watch::Message::Download,
            _ => return Task::none(),
        };
        self.watch(message)
    }

    fn subscription(&self) -> Subscription<Message> {
        let window = iced::event::listen_with(|event, _, _| match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back)) => {
                Some(Message::Back)
            }
            iced::Event::Window(window::Event::Focused) => Some(Message::Focused(true)),
            iced::Event::Window(window::Event::Unfocused) => Some(Message::Focused(false)),
            _ => None,
        });
        let watch = self.playing();
        let watch =
            watch.map_or_else(Subscription::none, |watch| watch.subscription().map(Message::Watch));
        let dragging = matches!(self.pages.last(), Some(Page::Playlists(page)) if page.dragging());
        let drop = if dragging {
            // Also where there is no video.
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::Playlists(playlists::Message::Drop))
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        let away = if self.away.is_some() {
            iced::time::every(Duration::from_secs(20)).map(|_| Message::CheckAway)
        } else {
            Subscription::none()
        };
        let preview = self.pictures.preview.as_ref();
        let preview = preview.map_or_else(Subscription::none, Preview::subscription);
        let preview = preview.map(Message::PreviewEvent);
        let check = iced::time::every(CHECK_AGAIN).map(|_| Message::Check);
        let keys = keyboard::listen().map(Message::Key);
        let opened = window::open_events().map(|_| Message::Opened);
        Subscription::batch([keys, window, opened, watch, preview, drop, away, check])
    }

    fn view(&self) -> Element<'_> {
        if let Some(lock) = &self.lock {
            return lock.view();
        }
        if self.welcome.is_some() {
            return welcome::view(&self.core);
        }
        if self.fullscreen
            && let Some(Page::Watch(watch, _)) = self.pages.last()
        {
            return watch.player(true);
        }
        if self.fullscreen
            && let Some(Page::Shorts(page, _)) = self.pages.last()
            && let Some(watch) = &page.watch
        {
            return mouse_area(watch.player(true))
                .on_scroll(|delta| Message::Shorts(shorts::Message::Wheel(delta)))
                .into();
        }
        responsive(move |size| {
            let small = size.width < NARROW;
            row![menu::view(self, small), self.content()].into()
        })
        .into()
    }

    fn content(&self) -> Element<'_> {
        let has_search = self.pages.last().is_some_and(Page::has_search);
        let search = (has_search || self.searching).then(|| -> Element<'_> {
            let field = text_input(&l10n().search_hint(), &self.typed)
                .id(SEARCH)
                .on_input(Message::Typed)
                .on_submit(Message::Submit)
                .size(17)
                .padding(0)
                .style(look::field);
            let refresh = look::icon_button(Icon::Refresh, 22.0, |theme| theme.palette().text);
            let can = self.pages.last().is_some_and(Page::can_reload);
            let refresh = refresh.on_press_maybe(can.then_some(Message::Refresh));
            let field = look::with_icon(Icon::Search, field);
            row![field, has_search.then_some(refresh)].spacing(10).align_y(Center).into()
        });
        let incognito = (has_search && self.core.library().incognito()).then(incognito_banner);
        let notices = self.notices.iter().map(|notice| look::notice(notice, None));
        let top: Vec<Element<'_>> = search.into_iter().chain(incognito).chain(notices).collect();
        let top = (!top.is_empty()).then(|| column(top).spacing(10).padding([14.0, PADDING]));
        let page = responsive(move |size| {
            let width = size.width - 2.0 * PADDING;
            let (names, pictures) = (&self.names, &self.pictures);
            if let Some(Page::Shorts(page, _)) = self.pages.last() {
                return page.view(size.width, size.height, &self.core, names, pictures);
            }
            let (mut padding, mut bar) = (PADDING, None);
            let page = match self.pages.last() {
                Some(Page::List(list)) => list.view(width, &self.core, names, pictures),
                Some(Page::Watch(watch, _)) => {
                    padding = 0.0;
                    let height = Watch::video_height(size.width, size.height);
                    bar = watch.shows_bar(height).then(|| watch.bar()).flatten();
                    watch.view(size.width, size.height, names, pictures)
                }
                Some(Page::Subscriptions(page)) => page.view(width, names, pictures),
                Some(Page::Niches(page)) => {
                    page.view(width, !self.core.library().incognito(), &self.core, names, pictures)
                }
                Some(Page::Playlists(page)) => {
                    let keeps = !self.core.library().incognito();
                    let mut favourites = self.core.feed(What::Favourites);
                    page.view(width, keeps, !favourites.more().is_empty(), names, pictures)
                }
                Some(Page::History(page)) => page.view(names, pictures),
                Some(Page::Downloads(page)) => page.view(names, pictures),
                // Above.
                Some(Page::Shorts(..)) => text("").into(),
                Some(Page::Settings(page)) => {
                    let Self { core, options, accounts, plugins, colors, .. } = self;
                    page.view(width, core, options, accounts, plugins, *colors)
                }
                None => text("").into(),
            };
            let corner = self.in_corner().and_then(Watch::corner);
            let bottom = if corner.is_some() { controls::CORNER_HEIGHT } else { 0.0 };
            let padding = iced::padding::horizontal(padding).bottom(bottom);
            let page = scrollable(container(page).padding(padding).width(Fill))
                .id(SCROLL)
                .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
                .width(Fill)
                .height(Fill)
                .style(look::scrollbar);
            stack![page].push(bar).push(corner).into()
        });
        container(column![top, page])
            .width(Fill)
            .height(Fill)
            // Everything but the video, which cuts a hole into it.
            .style(|theme: &Theme| container::background(theme.palette().background))
            .into()
    }
}

/// Says what incognito means, in a colour that nobody can miss.
fn incognito_banner<'a>() -> Element<'a> {
    let words =
        column![text(l10n().incognito()).font(look::BOLD), text(l10n().incognito_details()),];
    let leave = look::filled(l10n().incognito_leave(), look::BOLD)
        .style(look::chosen)
        .on_press(Message::ToggleIncognito);
    container(row![words.width(Fill), leave].spacing(20).align_y(Center))
        .padding([12, 18])
        .style(|theme: &Theme| {
            let primary = theme.extended_palette().primary.base;
            container::background(primary.color).color(primary.text)
        })
        .into()
}

/// Tells a site whom someone follows, if that is wanted. The library has it already.
fn tell(answer: Result<Answer<'static, ()>, LibraryError>, site: String) -> Task<Message> {
    match answer {
        Ok(answer) => Task::perform(answer, move |result| {
            Message::ToldSubscription(site.clone(), result.map_err(Arc::new))
        }),
        Err(error) => {
            log::warn!("{error}");
            Task::none()
        }
    }
}
