//! The page of a video, with the player.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::types::{self, Stream, VideoItem};
use curiosa_core::{
    CallError, Core, Download, LibraryError, Playback, Playlist, PlaylistId, SiteCreator,
    SiteNiche, SiteVideo, Source, l10n,
};
use curiosa_video::{Event, State, Video, VideoBuilder};
use iced::widget::{column, container, row, space, text, text_input};
use iced::{Center, Fill, Subscription, Task, padding, task};

use crate::card::{self, Names};
use crate::discussion::Discussion;
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, PADDING, colors, downloads, list, niches, words};

pub const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Narrower pages have everything below each other.
const TWO_COLUMNS: f32 = 760.0;
/// The bar with a small video, for when the page is scrolled down.
pub const BAR: f32 = 84.0;

/// The volume, which stays the same from one video to the next.
#[derive(Debug, Clone, Copy)]
pub struct Sound {
    pub volume: f64,
    pub muted: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Video(Event),
    Tick,
    MouseMoved,
    /// Opens or closes the menu with quality, speed and subtitles.
    ToggleMenu,
    TogglePlay,
    StartOver,
    Seek(f64),
    /// Goes this many seconds forward, or back.
    Skip(f64),
    Volume(f64),
    ToggleMute,
    Speed(f64),
    /// One step slower or faster.
    ChangeSpeed(isize),
    /// The index of a stream, or `None` for the downloaded file.
    Quality(Option<usize>),
    /// The ID of a track.
    Subtitles(Option<String>),
    ToggleSubtitles,
    /// Opens or closes the list of playlists.
    TogglePlaylists,
    /// Opens or closes the list to follow niches of the video.
    ToggleNiches,
    /// Adds the video to a playlist, or takes it out.
    Put(PlaylistId, bool),
    PlaylistName(String),
    CreatePlaylist,
    MoreComments,
    /// Shows or hides the replies to the comment with this ID.
    Replies(String),
    Download,
    /// Adds the video to the favourites on the site, or takes it out.
    Like(bool),
    /// Says whether the video was made with AI.
    MarkAi(bool),
    /// Plays it although it was made with AI.
    WatchAnyway,
}

pub struct Watch {
    pub id: u64,
    pub scroll: f32,
    core: Core,
    site: String,
    pub site_name: String,
    /// The video's ID, which the library uses too.
    video: String,
    /// Known before the details, if the video was in a list.
    pub item: Option<VideoItem>,
    pub details: Details,
    related: Vec<Arc<SiteVideo>>,
    /// How many of the related ones are hidden.
    hidden: usize,
    /// Whether the video counts as AI, and whether its creator does.
    ai: (bool, bool),
    /// Whether someone wants to watch it although it is AI.
    anyway: bool,
    pub player: Option<Player>,
    /// Which stream plays, and where the video is.
    pub playback: Playback,
    /// Why nothing plays.
    pub problem: Option<String>,
    pub moved: Instant,
    pub menu_open: bool,
    /// Whether someone follows the creator.
    pub subscribed: bool,
    /// Whether it is one of someone's favourites on the site, once that is known.
    liked: Option<bool>,
    playlists: Option<Playlists>,
    /// The niches of the video, with whether someone follows them.
    niches: Vec<(SiteNiche, bool)>,
    niches_open: bool,
    /// What the download of this video does, if there is one.
    download: Option<Download>,
    /// The finished download.
    pub file: Option<PathBuf>,
    pub discussion: Discussion,
    /// Whether another video follows this one.
    pub has_next: bool,
    /// Whether it is on the page for shorts, where it plays again and again.
    pub is_short: bool,
}

/// The list to choose playlists for the video from.
struct Playlists {
    all: Vec<Playlist>,
    /// The ones that have the video.
    chosen: Vec<PlaylistId>,
    /// Of a new one.
    name: String,
}

pub enum Details {
    /// Loading stops when this is dropped. The page for shorts loads them itself.
    Loading(#[allow(dead_code, reason = "it is only dropped")] Option<task::Handle>),
    Ready(Arc<types::Video>),
    Failed(Arc<CallError>),
}

pub struct Player {
    pub video: Video,
    /// The index, or `None` for the downloaded file.
    pub stream: Option<usize>,
}

impl Watch {
    pub fn new(
        id: u64,
        site: (String, String),
        video: &str,
        item: Option<VideoItem>,
        core: &Core,
    ) -> (Self, Task<crate::Message>) {
        let (details, task) = load(id, &site.0, video, core);
        let playback = Playback::new(core, &site.0, video);
        (Self::with(id, site, video, item, details, playback, core), task)
    }

    /// For the page with shorts, which gives it the details.
    pub fn short(id: u64, site_name: String, video: &SiteVideo, core: &Core) -> Self {
        let (site, item) = ((video.site.clone(), site_name), Some(video.item.clone()));
        let playback = Playback::short(core, video);
        let details = Details::Loading(None);
        let watch = Self::with(id, site, &video.item.id, item, details, playback, core);
        Self { is_short: true, ..watch }
    }

    /// The ordinary page of a short, which stays out of the history of other videos.
    pub fn page_of_short(
        id: u64,
        site_name: String,
        video: &SiteVideo,
        position: Duration,
        core: &Core,
    ) -> (Self, Task<crate::Message>) {
        let (site, item) = ((video.site.clone(), site_name), Some(video.item.clone()));
        let (details, task) = load(id, &video.site, &video.item.id, core);
        let mut playback = Playback::short(core, video);
        playback.seek(position);
        (Self::with(id, site, &video.item.id, item, details, playback, core), task)
    }

    fn with(
        id: u64,
        site: (String, String),
        video: &str,
        item: Option<VideoItem>,
        details: Details,
        playback: Playback,
        core: &Core,
    ) -> Self {
        let mut watch = Self {
            id,
            scroll: 0.0,
            core: core.clone(),
            site: site.0,
            site_name: site.1,
            video: video.to_owned(),
            item,
            details,
            related: vec![],
            hidden: 0,
            ai: (false, false),
            anyway: false,
            player: None,
            playback,
            problem: None,
            moved: Instant::now(),
            menu_open: false,
            subscribed: false,
            liked: None,
            playlists: None,
            niches: vec![],
            niches_open: false,
            download: None,
            file: None,
            discussion: Discussion::default(),
            has_next: false,
            is_short: false,
        };
        watch.refresh(core);
        watch
    }

    /// Whether this is the page of a video.
    pub fn is_of(&self, video: &SiteVideo) -> bool {
        self.site == video.site && self.video == video.item.id
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.details, Details::Loading(_))
    }

    /// Loads everything again, because the addresses of the streams expire. It continues where it
    /// was.
    pub fn reload(&mut self, video: &str, sound: Sound, core: &Core) -> Task<crate::Message> {
        self.stop();
        self.problem = None;
        let (details, task) = load(self.id, &self.site, video, core);
        self.details = details;
        self.refresh(core);
        self.play_file(sound);
        task
    }

    /// Closes the video, but remembers where it was.
    pub fn stop(&mut self) {
        self.playback.stop();
        self.player = None;
        self.menu_open = false;
    }

    /// Takes the result of loading the details, and starts the video.
    pub fn loaded(
        &mut self,
        result: Result<Arc<types::Video>, Arc<CallError>>,
        sound: Sound,
        core: &Core,
    ) -> Task<crate::Message> {
        let details = match result {
            Ok(details) => details,
            Err(error) => {
                log::info!("{}: {}", self.site, words::error(&self.site_name, &error));
                self.details = Details::Failed(error);
                return Task::none();
            }
        };
        match &details.media {
            Ok(media) => {
                self.playback.loaded(media);
                for (index, stream) in media.streams.iter().enumerate() {
                    let Stream { protocol, quality, codec, .. } = stream;
                    log::info!(
                        "{}: stream {index}: {protocol:?}, {quality:?}, {codec:?}",
                        self.site
                    );
                }
            }
            Err(error) => log::info!("{}: no streams: {error:?}", self.site),
        }
        self.item = Some(details.item.clone());
        self.liked = core.is_liked(&self.site, &details);
        self.details = Details::Ready(details);
        self.refresh(core);
        self.start(sound, core)
    }

    /// Plays the video once its details are there, unless it plays already or is hidden.
    pub fn start(&mut self, sound: Sound, core: &Core) -> Task<crate::Message> {
        let Details::Ready(details) = &self.details else { return Task::none() };
        if self.is_hidden() {
            return Task::none();
        }
        let streams = details.media.as_ref().map_or(&[][..], |media| &media.streams);
        let first = self.playback.first(false, streams);
        if self.player.is_none() {
            self.play_file(sound);
        }
        // There is no file, or it didn't work.
        if self.player.is_none()
            && let Some(first) = first
        {
            self.open_in_library();
            self.play(first, sound);
        }
        if self.discussion.is_new() && !self.is_short {
            return self.discussion.more(self.id, &self.site, &self.video, core);
        }
        Task::none()
    }

    /// Plays the downloaded file, if there is one. That doesn't need the site.
    pub fn play_file(&mut self, sound: Sound) {
        if self.file.is_some() && self.problem.is_none() {
            self.open_in_library();
            self.play(Source::File, sound);
        }
    }

    /// Adds it to the history, and finds out where to carry on.
    fn open_in_library(&mut self) {
        if let Some(video) = self.as_item() {
            self.playback.open(&video);
        }
    }

    /// Where the video is.
    pub fn position(&self) -> Duration {
        self.playback.position()
    }

    pub fn is_playing(&self) -> bool {
        let state = self.player.as_ref().map(|player| player.video.state());
        matches!(state, Some(State::Playing | State::Buffering | State::Loading))
    }

    pub fn pause(&self) {
        if let Some(player) = &self.player {
            player.video.pause();
        }
    }

    /// Whether not to play it, because it was made with AI. Someone who downloaded it wants to see it.
    pub fn is_hidden(&self) -> bool {
        self.ai.0 && !self.anyway && self.file.is_none() && self.core.library().settings().hide_ai
    }

    /// Asks the library about the creator, the playlists and what was made with AI.
    pub fn refresh(&mut self, core: &Core) {
        self.refresh_download(core);
        let library = self.core.library();
        let video = self.as_item();
        let creator = video.as_ref().and_then(|video| video.item.creator.as_ref());
        self.ai = (
            video.as_ref().is_some_and(|video| library.is_ai(video)),
            creator.is_some_and(|creator| library.is_ai_creator(&self.site, creator)),
        );
        // Someone who marks a video doesn't have to stop watching it.
        self.anyway |= self.player.is_some();
        if let Details::Ready(details) = &self.details {
            let related = details.related.iter();
            let related =
                related.map(|item| SiteVideo { site: self.site.clone(), item: item.clone() });
            let (hidden, related): (Vec<_>, Vec<_>) = related.partition(|item| library.hides(item));
            self.hidden = hidden.len();
            self.related = related.into_iter().map(Arc::new).collect();
        }
        let subscribed = self
            .creator()
            .map(|creator| self.core.library().is_subscribed(&creator.site, &creator.item.id));
        self.subscribed = log_problem(subscribed.transpose()).flatten().unwrap_or(false);
        self.niches = match &self.details {
            Details::Ready(video) if !video.niches.is_empty() => {
                let followed = log_problem(self.core.library().followed_niches());
                let followed = followed.unwrap_or_default();
                let niches = video.niches.iter().map(|item| {
                    let is_it =
                        |other: &SiteNiche| other.site == self.site && other.item.id == item.id;
                    let niche = SiteNiche { site: self.site.clone(), item: item.clone() };
                    (niche, followed.iter().any(is_it))
                });
                niches.collect()
            }
            _ => vec![],
        };
        if let Some(playlists) = &mut self.playlists {
            let all = log_problem(self.core.library().playlists()).unwrap_or_default();
            let chosen = log_problem(self.core.library().playlists_with(&self.site, &self.video));
            playlists.all = all;
            playlists.chosen = chosen.unwrap_or_default();
        }
    }

    pub fn refresh_download(&mut self, core: &Core) {
        let all = log_problem(core.downloads()).unwrap_or_default().into_iter();
        let mut same = all.filter(|download| {
            download.video.site == self.site && download.video.item.id == self.video
        });
        self.download = same.next();
        let file = self.as_item().map(|video| self.core.library().downloaded(&video));
        self.file = log_problem(file.transpose()).flatten().flatten();
    }

    pub fn creator(&self) -> Option<SiteCreator> {
        let item = self.item.as_ref()?.creator.clone()?;
        Some(SiteCreator { site: self.site.clone(), item })
    }

    /// With the ID that this page has, because the site's answer can have another one.
    fn as_item(&self) -> Option<SiteVideo> {
        let item = VideoItem { id: self.video.clone(), ..self.item.clone()? };
        Some(SiteVideo { site: self.site.clone(), item })
    }

    pub fn streams(&self) -> &[Stream] {
        match &self.details {
            Details::Ready(details) => details.media.as_ref().map_or(&[], |media| &media.streams),
            _ => &[],
        }
    }

    /// Plays a stream, or the downloaded file.
    fn play(&mut self, source: Source, sound: Sound) {
        let speed = self.player.as_ref().map(|player| player.video.speed());
        // The old one has to stop first.
        self.stop();
        self.problem = None;
        let builder = match source {
            Source::Stream(index) => self.stream(index),
            Source::File => self.file.as_ref().and_then(|file| {
                let uri = gstreamer::glib::filename_to_uri(file, None).ok()?;
                Some(Video::builder(&uri))
            }),
        };
        let Some(builder) = builder else { return };
        let corrects = colors::corrects(&self.core.library().settings());
        // Most videos of the sites don't say which colors they use.
        let builder = builder.rgb_for_bt709(corrects).bt709_for_untagged_hd(true);
        let video = match builder.build() {
            Ok(video) => video,
            Err(error) => {
                self.problem = Some(words::playback(&error));
                return;
            }
        };
        video.set_volume(sound.volume);
        video.set_muted(sound.muted);
        if let Some(speed) = speed {
            video.set_speed(speed);
        }
        let position = self.playback.play(source);
        if !position.is_zero() {
            video.seek(position);
        }
        video.play();
        let stream = match source {
            Source::Stream(index) => Some(index),
            Source::File => None,
        };
        self.player = Some(Player { video, stream });
    }

    fn stream(&self, index: usize) -> Option<VideoBuilder> {
        let Details::Ready(details) = &self.details else { return None };
        let media = details.media.as_ref().ok()?;
        let stream = media.streams.get(index)?;
        let mut builder = Video::builder(&stream.url);
        for header in &stream.headers {
            builder = builder.header(&header.name, &header.value);
        }
        if let Some(login) = self.core.media_authorization(&self.site, &stream.url) {
            builder = builder.header("Authorization", &login);
        }
        // The video crate takes one file.
        if let Some(subtitle) = media.subtitles.first() {
            builder = builder.subtitles(&subtitle.url);
        }
        Some(builder)
    }

    pub fn update(
        &mut self,
        message: Message,
        sound: &mut Sound,
        core: &Core,
    ) -> Task<crate::Message> {
        match message {
            Message::ToggleNiches => self.niches_open = !self.niches_open,
            Message::TogglePlaylists => {
                self.playlists = match self.playlists {
                    Some(_) => None,
                    None => Some(Playlists { all: vec![], chosen: vec![], name: String::new() }),
                };
                self.refresh(core);
            }
            Message::Put(playlist, put) => {
                let Some(video) = self.as_item() else { return Task::none() };
                log_problem(if put {
                    self.core.library().add_to_playlist(playlist, &video)
                } else {
                    self.core.library().remove_from_playlist(playlist, &self.site, &self.video)
                });
                self.refresh(core);
            }
            Message::PlaylistName(name) => {
                if let Some(playlists) = &mut self.playlists {
                    playlists.name = name;
                }
            }
            Message::CreatePlaylist => {
                let Some(video) = self.as_item() else { return Task::none() };
                let Some(playlists) = &mut self.playlists else { return Task::none() };
                let name = std::mem::take(&mut playlists.name);
                if !name.trim().is_empty() {
                    let created = self.core.library().create_playlist(name.trim());
                    let added =
                        created.and_then(|id| self.core.library().add_to_playlist(id, &video));
                    log_problem(added);
                }
                self.refresh(core);
            }
            Message::Replies(comment) => self.discussion.toggle(comment),
            Message::MoreComments => {
                return self.discussion.more(self.id, &self.site, &self.video, core);
            }
            Message::Download => {
                // If it is there already, this carries on with it.
                if let Some(video) = self.as_item() {
                    log_problem(core.download(&video, &downloads::usual_folder()));
                }
                self.refresh_download(core);
            }
            Message::Like(like) => {
                // As if it was done, because waiting for the site would look broken.
                self.liked = Some(like);
                let (id, answer) = (self.id, core.set_liked(&self.site, &self.video, like));
                return Task::perform(answer, move |result| {
                    crate::Message::Liked(id, like, result.map_err(Arc::new))
                });
            }
            Message::MarkAi(ai) => {
                let Some(video) = self.as_item() else { return Task::none() };
                log_problem(self.core.library().mark_ai(&video, ai));
                self.refresh(core);
                return self.start(*sound, core);
            }
            Message::WatchAnyway => {
                self.anyway = true;
                return self.start(*sound, core);
            }
            message => self.control(message, sound),
        }
        Task::none()
    }

    /// Takes back a like that the site didn't take. Returns what to tell.
    pub fn not_liked(&mut self, like: bool, error: &CallError) -> String {
        self.liked = Some(!like);
        words::error(&self.site_name, error)
    }

    /// What the player does.
    fn control(&mut self, message: Message, sound: &mut Sound) {
        let Some(player) = &mut self.player else { return };
        let video = &player.video;
        match message {
            Message::Video(Event::State(state)) => {
                if matches!(state, State::Playing | State::Paused) {
                    self.playback.works();
                }
                if state == State::Ended {
                    self.playback.ended();
                    if self.is_short {
                        video.seek(self.playback.beginning());
                        video.play();
                    }
                }
                let (index, size, memory) = (player.stream, video.size(), video.memory());
                log::info!("{}: stream {index:?} is {state:?}, {size:?}, {memory:?}", self.site);
            }
            Message::Video(Event::Error(error)) => {
                log::warn!("{}: stream {:?}: {error}", self.site, player.stream);
                let streams = match &self.details {
                    Details::Ready(details) => {
                        details.media.as_ref().map_or(&[][..], |media| &media.streams)
                    }
                    _ => &[],
                };
                match self.playback.failed(streams) {
                    Some(next) => self.play(next, *sound),
                    None => {
                        self.stop();
                        self.problem = Some(words::playback(&error));
                    }
                }
            }
            Message::Video(_) => {}
            Message::Tick => {
                let stopped = matches!(video.state(), State::Paused | State::Ended);
                let position = video.position();
                if self.playback.at(position, video.duration(), stopped) {
                    let size = video.size();
                    log::info!("{}: at {} s, {size:?}", self.site, position.as_secs());
                }
            }
            Message::MouseMoved => self.moved = Instant::now(),
            Message::ToggleMenu => {
                self.menu_open = !self.menu_open;
                self.moved = Instant::now();
            }
            Message::StartOver => self.seek(0.0),
            Message::TogglePlay => {
                self.moved = Instant::now();
                match video.state() {
                    State::Playing | State::Buffering => video.pause(),
                    State::Ended => {
                        video.seek(self.playback.beginning());
                        video.play();
                    }
                    _ => video.play(),
                }
            }
            Message::Seek(position) => self.seek(position),
            Message::Skip(seconds) => self.seek(self.playback.position().as_secs_f64() + seconds),
            Message::Volume(volume) => {
                *sound = Sound { volume: volume.clamp(0.0, 1.0), muted: false };
                video.set_volume(sound.volume);
                video.set_muted(false);
                self.moved = Instant::now();
            }
            Message::ToggleMute => {
                sound.muted = !sound.muted;
                video.set_muted(sound.muted);
                self.moved = Instant::now();
            }
            Message::Speed(speed) => {
                video.set_speed(speed);
                self.moved = Instant::now();
            }
            Message::ChangeSpeed(step) => {
                let now = SPEEDS.iter().position(|speed| *speed >= video.speed());
                let next = now.unwrap_or(0).saturating_add_signed(step).min(SPEEDS.len() - 1);
                video.set_speed(SPEEDS[next]);
                self.moved = Instant::now();
            }
            Message::Quality(stream) => {
                self.play(stream.map_or(Source::File, Source::Stream), *sound);
            }
            Message::Subtitles(track) => video.set_subtitles(track.as_deref()),
            Message::ToggleSubtitles => {
                let first = video.subtitle_tracks().into_iter().next().map(|track| track.id);
                video.set_subtitles(first.filter(|_| video.subtitles().is_none()).as_deref());
                self.moved = Instant::now();
            }
            // These don't need a player.
            Message::TogglePlaylists
            | Message::ToggleNiches
            | Message::Put(..)
            | Message::PlaylistName(_)
            | Message::CreatePlaylist
            | Message::MoreComments
            | Message::Replies(_)
            | Message::Download
            | Message::Like(_)
            | Message::MarkAi(_)
            | Message::WatchAnyway => {}
        }
    }

    fn seek(&mut self, seconds: f64) {
        let Some(player) = &self.player else { return };
        let position = Duration::try_from_secs_f64(seconds).unwrap_or_default();
        player.video.seek(self.playback.seek(position));
        self.moved = Instant::now();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let Some(player) = &self.player else { return Subscription::none() };
        Subscription::batch([
            player.video.events().map(Message::Video),
            iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick),
        ])
    }

    pub fn title(&self) -> &str {
        self.item.as_ref().map_or("", |item| &item.title)
    }

    /// How high the video is on a page with this size. There has to be space for the title and the
    /// buttons below it.
    pub fn video_height(width: f32, height: f32) -> f32 {
        (width * 9.0 / 16.0).min(height - 190.0).max(200.0)
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        height: f32,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let height = Self::video_height(width, height);
        let player: Element<'_> = if self.shows_bar(height) {
            // The bar has the video then, and it can only be in one place.
            space().into()
        } else {
            self.player(false)
        };
        let player = container(player).width(Fill).height(height);

        let Details::Ready(details) = &self.details else {
            let about = column![self.heading()].padding([18.0, PADDING]);
            return column![player, about].into();
        };
        let width = width - 2.0 * PADDING;
        let two_columns = width >= TWO_COLUMNS;
        let right = if two_columns { (width * 0.36).round() } else { width };
        let left = if two_columns { width - right - 32.0 } else { width };
        let related = (!self.related.is_empty() || self.hidden > 0).then(|| {
            let title = text(l10n().related()).size(22).font(look::BOLD).line_height(1.1);
            let hidden = look::hidden_ai(self.hidden as u32);
            column![title, hidden, card::grid(&self.related, left, names, pictures)]
                .spacing(12)
                .padding(padding::top(24))
        });
        let about = column![self.heading(), self.about(details), related].width(left);
        let discussion = container(self.discussion.view(&self.site_name)).width(right);
        let below: Element<'_> = if two_columns {
            row![about, discussion].spacing(32).into()
        } else {
            column![about, discussion].spacing(24).into()
        };
        column![player, container(below).padding([18.0, PADDING])].into()
    }

    /// What is beside a short.
    pub fn about_short(&self) -> Element<'_> {
        let watch = crate::Message::Watch;
        let keeps = !self.core.library().incognito();
        let title: String = self.title().chars().take(160).collect();
        let creator = self.creator().map(|creator| {
            let subscribe = list::subscribe(&creator, self.subscribed, keeps);
            let SiteCreator { site, item } = creator;
            let name = container(text(item.name.clone()).font(look::BOLD)).center_y(Fill);
            let name = iced::widget::button(name)
                .height(look::HEIGHT)
                .padding(0)
                .style(look::plain)
                .on_press(crate::Message::Creator(site, item.id, item.name));
            row![name, subscribe].spacing(14).align_y(Center).wrap()
        });
        let length = self.item.as_ref().and_then(|item| item.duration);
        let length = length.map(|seconds| words::time(Duration::from_secs(seconds.into())));
        let facts = [l10n().on_site(&*self.site_name)].into_iter().chain(length);
        let facts = text(facts.collect::<Vec<_>>().join(", ")).style(text::secondary);
        let like = self.core.sends_likes(&self.site).then_some(self.liked).flatten();
        let like = like.map(|liked| {
            let (icon, words) =
                if liked { (Icon::Liked, l10n().liked()) } else { (Icon::Like, l10n().like()) };
            look::action(icon, words).on_press(watch(Message::Like(!liked)))
        });
        let playlists = look::action(Icon::Add, l10n().add_to_playlist())
            .on_press_maybe(keeps.then_some(watch(Message::TogglePlaylists)));
        let (words, works) = words::download_button(self.download.as_ref());
        let download = look::action(Icon::Downloads, words)
            .on_press_maybe((works && keeps).then_some(watch(Message::Download)));
        let copy = match &self.details {
            Details::Ready(details) => Some(
                look::action(Icon::Link, l10n().copy_link())
                    .on_press(crate::Message::Copy(details.url.clone())),
            ),
            _ => None,
        };
        let more = look::words_button(l10n().short_more())
            .style(look::link)
            .on_press(crate::Message::Shorts(crate::shorts::Message::Open));
        column![look::heading(title, 22.0), creator, facts, self.niches(keeps), like, playlists]
            .push(self.playlists.as_ref().map(playlists_view))
            .push(download)
            .push(copy)
            .push(more)
            .into()
    }

    fn niches(&self, keeps: bool) -> Option<Element<'_>> {
        let toggle = crate::Message::Watch(Message::ToggleNiches);
        if self.niches_open {
            return Some(niches::choose(&self.niches, keeps, toggle));
        }
        let niches = niches::names(&self.niches, &toggle)?;
        Some(container(niches).padding(padding::vertical(8)).into())
    }

    fn heading(&self) -> Element<'_> {
        text(self.title()).size(28).font(look::BOLD).line_height(1.1).into()
    }

    /// Everything below the title, but above other videos.
    fn about<'a>(&'a self, details: &'a types::Video) -> Element<'a> {
        let watch = crate::Message::Watch;
        let person = |who: &'a types::CreatorItem, font| {
            let (site, id, name) = (self.site.clone(), who.id.clone(), who.name.clone());
            iced::widget::button(container(text(&who.name).font(font)).center_y(Fill))
                .height(look::HEIGHT)
                .padding(0)
                .style(look::plain)
                .on_press(crate::Message::Creator(site, id, name))
        };
        // The uploader is often one of the performers.
        let creator = details.item.creator.as_ref();
        let others = details.performers.iter();
        let others = others.filter(|who| creator.is_none_or(|creator| creator.id != who.id));
        let mut others = others.peekable();

        // Nothing is added while it is incognito.
        let keeps = !self.core.library().incognito();
        let subscribe =
            self.creator().map(|creator| list::subscribe(&creator, self.subscribed, keeps));
        let playlists = look::action(Icon::Add, l10n().add_to_playlist())
            .on_press_maybe(keeps.then_some(watch(Message::TogglePlaylists)));
        let like = self.core.sends_likes(&self.site).then_some(self.liked).flatten();
        let like = like.map(|liked| {
            let (icon, words) =
                if liked { (Icon::Liked, l10n().liked()) } else { (Icon::Like, l10n().like()) };
            look::action(icon, words).on_press(watch(Message::Like(!liked)))
        });
        let copy = look::action(Icon::Link, l10n().copy_link())
            .on_press(crate::Message::Copy(details.url.clone()));
        let (words, works) = words::download_button(self.download.as_ref());
        let download = look::action(Icon::Downloads, words)
            .on_press_maybe((works && keeps).then_some(watch(Message::Download)));
        let actions = row![creator.map(|creator| person(creator, look::BOLD)), subscribe]
            .push(playlists)
            .push(download)
            .push(copy)
            .push(like)
            .spacing(18)
            .align_y(Center)
            .wrap();

        let facts =
            text(words::about(&self.site_name, &details.item, words::now())).style(text::secondary);
        // As high as the text beside it.
        let mark = |words: String, message| {
            iced::widget::button(text(words)).padding(0).style(look::link).on_press(message)
        };
        let words = if self.ai.0 { l10n().not_ai() } else { l10n().mark_ai() };
        let mark_video = keeps.then(|| mark(words, watch(Message::MarkAi(!self.ai.0))));
        let mark_creator = self.creator().filter(|_| keeps).map(|creator| {
            let words =
                if self.ai.1 { l10n().uploader_not_ai() } else { l10n().mark_uploader_ai() };
            mark(words, crate::Message::MarkAiCreator(creator, !self.ai.1))
        });
        let facts = row![facts, mark_video, mark_creator].spacing(18).wrap();
        let with = others.peek().is_some().then(|| {
            let with = container(text(l10n().with()).style(text::secondary)).center_y(look::HEIGHT);
            row![with].extend(others.map(|who| person(who, look::MEDIUM).into())).spacing(14).wrap()
        });
        let tags = (!details.tags.is_empty()).then(|| {
            let tags = details.tags.iter().map(|tag| {
                iced::widget::button(text(tag))
                    .padding(0)
                    .style(look::link)
                    .on_press(crate::Message::Search(tag.clone()))
                    .into()
            });
            container(row(tags).spacing(18).wrap().vertical_spacing(8)).padding(padding::top(8))
        });
        let description = details.description.as_ref();
        let description = description.map(|words| container(text(words)).padding(padding::top(12)));
        column![
            actions,
            self.playlists.as_ref().map(playlists_view),
            container(facts).padding(padding::top(4)),
            with,
            self.niches(keeps),
            tags,
            description
        ]
        .padding(padding::top(4))
        .into()
    }
}

fn load(id: u64, site: &str, video: &str, core: &Core) -> (Details, Task<crate::Message>) {
    let task = Task::perform(core.video(site, video.to_owned()), move |result| {
        crate::Message::Details(id, result.map(Arc::new).map_err(Arc::new))
    });
    let (task, handle) = task.abortable();
    (Details::Loading(Some(handle.abort_on_drop())), task)
}

/// The video goes on without the library.
pub fn log_problem<T>(result: Result<T, LibraryError>) -> Option<T> {
    result.inspect_err(|error| log::warn!("{error}")).ok()
}

/// Where someone chooses playlists for a video.
fn playlists_view(playlists: &Playlists) -> Element<'_> {
    let watch = crate::Message::Watch;
    let all = playlists.all.iter().map(|playlist| {
        let chosen = playlists.chosen.contains(&playlist.id);
        let words = if chosen { l10n().in_playlist(&playlist.name) } else { playlist.name.clone() };
        let font = if chosen { look::BOLD } else { look::FONT };
        iced::widget::button(container(text(words).font(font)).center_y(Fill))
            .height(look::HEIGHT)
            .padding([0, 14])
            .style(if chosen { look::chosen } else { look::plain })
            .on_press(watch(Message::Put(playlist.id, !chosen)))
            .into()
    });
    let name = text_input(&l10n().new_playlist(), &playlists.name)
        .on_input(move |name| watch(Message::PlaylistName(name)))
        .on_submit(watch(Message::CreatePlaylist))
        .padding([0, 14])
        .style(look::field);
    let create = look::filled(l10n().create(), look::BOLD).style(look::plain).on_press_maybe(
        (!playlists.name.trim().is_empty()).then_some(watch(Message::CreatePlaylist)),
    );
    let content = column![row(all).wrap(), row![name, create].align_y(Center)];
    container(container(content).width(Fill).style(look::panel)).padding([8, 0]).into()
}
