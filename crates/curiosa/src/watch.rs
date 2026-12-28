//! The page of a video, with the player.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::types::{self, Stream, VideoItem};
use curiosa_core::{
    CallError, Core, DownloadState, LibraryError, Playlist, PlaylistId, SiteCreator, SiteVideo,
    best_stream,
};
use curiosa_video::{Event, State, Video, VideoBuilder};
use iced::widget::{column, container, row, space, text, text_input};
use iced::{Center, Fill, Subscription, Task, padding, task};

use crate::card::{self, Names};
use crate::discussion::Discussion;
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, PADDING, downloads, list, words};

/// How far the video moves before the library remembers it. Closing the page does that too.
const SAVE: Duration = Duration::from_secs(5);
/// How long it says that it carried on.
const CARRIED: Duration = Duration::from_secs(8);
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
    /// Where to start, and later where the video is.
    pub position: Duration,
    /// What the library has.
    saved: Duration,
    /// Whether it counts as watched.
    pub seen: bool,
    /// Why nothing plays.
    pub problem: Option<String>,
    pub moved: Instant,
    pub menu_open: bool,
    /// Where it was the last time, until some seconds after that.
    pub carried: Option<Duration>,
    /// Whether someone follows the creator.
    pub subscribed: bool,
    /// Whether it is one of someone's favourites on the site, once that is known.
    liked: Option<bool>,
    playlists: Option<Playlists>,
    /// What the download of this video does, if there is one.
    download: Option<DownloadState>,
    /// The finished download.
    pub file: Option<PathBuf>,
    pub discussion: Discussion,
    /// Whether another video follows this one.
    pub has_next: bool,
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
    /// Loading stops when this is dropped.
    Loading(#[allow(dead_code, reason = "it is only dropped")] task::Handle),
    Ready(Arc<types::Video>),
    Failed(Arc<CallError>),
}

pub struct Player {
    pub video: Video,
    /// The index, or `None` for the downloaded file.
    pub stream: Option<usize>,
    /// Whether there was a picture.
    worked: bool,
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
            position: Duration::ZERO,
            saved: Duration::ZERO,
            seen: false,
            problem: None,
            moved: Instant::now(),
            menu_open: false,
            carried: None,
            subscribed: false,
            liked: None,
            playlists: None,
            download: None,
            file: None,
            discussion: Discussion::default(),
            has_next: false,
        };
        watch.refresh(core);
        (watch, task)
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
        self.save_position(true);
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
        self.liked = details.favourite;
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
        let stream =
            details.media.as_ref().ok().map(|media| {
                best_stream(&media.streams, self.core.library().settings().max_height)
            });
        if self.player.is_none() {
            self.play_file(sound);
        }
        // There is no file, or it didn't work.
        if self.player.is_none() && stream.is_some() {
            self.open_in_library();
            self.play(stream, sound);
        }
        if self.discussion.is_new() {
            return self.discussion.more(self.id, &self.site, &self.video, core);
        }
        Task::none()
    }

    /// Plays the downloaded file, if there is one. That doesn't need the site.
    pub fn play_file(&mut self, sound: Sound) {
        if self.file.is_some() && self.problem.is_none() {
            self.open_in_library();
            self.play(None, sound);
        }
    }

    /// Adds it to the history, and finds out where to carry on.
    fn open_in_library(&mut self) {
        let Some(video) = self.as_item() else { return };
        // After going back to this page, it already has a position.
        if let Some(position) = log_problem(self.core.library().open_video(&video)).flatten()
            && self.position.is_zero()
        {
            self.position = position;
            self.carried = Some(position);
        }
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
        self.download = same.next().map(|download| download.state);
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

    /// Remembers where the video is, also on the site if someone wants that.
    fn save_position(&mut self, stopped: bool) {
        let Some(player) = self.player.as_ref().filter(|player| player.worked) else { return };
        let length = player.video.duration();
        let result = self.core.watched_to(&self.site, &self.video, self.position, length, stopped);
        self.seen = log_problem(result).unwrap_or(self.seen);
        self.saved = self.position;
    }

    pub fn streams(&self) -> &[Stream] {
        match &self.details {
            Details::Ready(details) => details.media.as_ref().map_or(&[], |media| &media.streams),
            _ => &[],
        }
    }

    /// Plays a stream, or the downloaded file.
    fn play(&mut self, stream: Option<usize>, sound: Sound) {
        let speed = self.player.as_ref().map(|player| player.video.speed());
        // The old one has to stop first.
        self.stop();
        self.problem = None;
        let builder = match stream {
            Some(index) => self.stream(index),
            None => self.file.as_ref().and_then(|file| {
                let uri = gstreamer::glib::filename_to_uri(file, None).ok()?;
                Some(Video::builder(&uri))
            }),
        };
        let Some(builder) = builder else { return };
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
        if !self.position.is_zero() {
            video.seek(self.position);
        }
        video.play();
        self.player = Some(Player { video, stream, worked: false });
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
                let (id, answer) = (self.id, core.set_favourite(&self.site, &self.video, like));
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
                player.worked |= matches!(state, State::Playing | State::Paused);
                let (index, size, memory) = (player.stream, video.size(), video.memory());
                log::info!("{}: stream {index:?} is {state:?}, {size:?}, {memory:?}", self.site);
            }
            Message::Video(Event::Error(error)) => {
                log::warn!("{}: stream {:?}: {error}", self.site, player.stream);
                let next = player.stream.map_or(0, |stream| stream + 1);
                // Perhaps this one is not for us, so try the next best.
                if !player.worked && next < self.streams().len() {
                    self.play(Some(next), *sound);
                } else {
                    self.stop();
                    self.problem = Some(words::playback(&error));
                }
            }
            Message::Video(_) => {}
            Message::Tick => {
                // Before there is a picture, it can still be 0 instead of where it starts.
                if player.worked {
                    self.position = video.position();
                    self.carried =
                        self.carried.filter(|carried| self.position < *carried + CARRIED);
                    // At once if it is paused or at its end, because nothing may follow.
                    let stopped = matches!(video.state(), State::Paused | State::Ended);
                    let change = self.position.abs_diff(self.saved);
                    if change >= SAVE || stopped && !change.is_zero() {
                        let size = video.size();
                        log::info!("{}: at {} s, {size:?}", self.site, self.position.as_secs());
                        self.save_position(stopped);
                    }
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
                    _ => video.play(),
                }
            }
            Message::Seek(position) => self.seek(position),
            Message::Skip(seconds) => self.seek(self.position.as_secs_f64() + seconds),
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
            Message::Quality(stream) => self.play(stream, *sound),
            Message::Subtitles(track) => video.set_subtitles(track.as_deref()),
            Message::ToggleSubtitles => {
                let first = video.subtitle_tracks().into_iter().next().map(|track| track.id);
                video.set_subtitles(first.filter(|_| video.subtitles().is_none()).as_deref());
                self.moved = Instant::now();
            }
            // These don't need a player.
            Message::TogglePlaylists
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
        let end = player.video.duration().unwrap_or(Duration::MAX);
        self.carried = None;
        self.position = Duration::try_from_secs_f64(seconds).unwrap_or_default().min(end);
        player.video.seek(self.position);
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
            let title = text("Related").size(22).font(look::BOLD).line_height(1.1);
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
        let playlists = look::action(Icon::Add, "Add to playlist")
            .on_press_maybe(keeps.then_some(watch(Message::TogglePlaylists)));
        let like = self.core.sends_favourites(&self.site).then_some(self.liked).flatten();
        let like = like.map(|liked| {
            let (icon, words) = if liked { (Icon::Liked, "Liked") } else { (Icon::Like, "Like") };
            look::action(icon, words).on_press(watch(Message::Like(!liked)))
        });
        let copy = look::action(Icon::Link, "Copy link")
            .on_press(crate::Message::Copy(details.url.clone()));
        let (words, works): (String, _) = match &self.download {
            None => ("Download".into(), keeps),
            Some(DownloadState::Waiting) => ("Waiting to download".into(), false),
            Some(DownloadState::Running { progress: Some(progress), .. }) => {
                (format!("Downloading, {:.0}%", progress * 100.0), false)
            }
            Some(DownloadState::Running { .. }) => ("Downloading".into(), false),
            Some(DownloadState::Finishing) => ("Almost downloaded".into(), false),
            Some(DownloadState::Paused) => ("Resume download".into(), keeps),
            Some(DownloadState::Failed(_)) => ("Download again".into(), keeps),
            // Someone deleted the file.
            Some(DownloadState::Done) if self.file.is_none() => ("Download again".into(), keeps),
            Some(DownloadState::Done) => ("Downloaded".into(), false),
        };
        let download = look::action(Icon::Downloads, words)
            .on_press_maybe(works.then_some(watch(Message::Download)));
        let actions = row![creator.map(|creator| person(creator, look::BOLD)), subscribe]
            .push(playlists)
            .push(download)
            .push(copy)
            .push(like)
            .spacing(18)
            .align_y(Center)
            .wrap();

        let facts = text(words::about(&self.site_name, &details.item)).style(text::secondary);
        // As high as the text beside it.
        let mark = |words, message| {
            iced::widget::button(text(words)).padding(0).style(look::link).on_press(message)
        };
        let words = if self.ai.0 { "Not AI" } else { "Mark as AI" };
        let mark_video = keeps.then(|| mark(words, watch(Message::MarkAi(!self.ai.0))));
        let mark_creator = self.creator().filter(|_| keeps).map(|creator| {
            let words = if self.ai.1 { "Uploader isn't AI" } else { "Mark uploader as AI" };
            mark(words, crate::Message::MarkAiCreator(creator, !self.ai.1))
        });
        let facts = row![facts, mark_video, mark_creator].spacing(18).wrap();
        let with = others.peek().is_some().then(|| {
            let with = container(text("With").style(text::secondary)).center_y(look::HEIGHT);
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
    (Details::Loading(handle.abort_on_drop()), task)
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.save_position(true);
    }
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
        let words = if chosen { format!("In {}", playlist.name) } else { playlist.name.clone() };
        let font = if chosen { look::BOLD } else { look::FONT };
        iced::widget::button(container(text(words).font(font)).center_y(Fill))
            .height(look::HEIGHT)
            .padding([0, 14])
            .style(if chosen { look::chosen } else { look::plain })
            .on_press(watch(Message::Put(playlist.id, !chosen)))
            .into()
    });
    let name = text_input("New playlist", &playlists.name)
        .on_input(move |name| watch(Message::PlaylistName(name)))
        .on_submit(watch(Message::CreatePlaylist))
        .padding([0, 14])
        .style(look::field);
    let create = look::filled("Create", look::BOLD).style(look::plain).on_press_maybe(
        (!playlists.name.trim().is_empty()).then_some(watch(Message::CreatePlaylist)),
    );
    let content = column![row(all).wrap(), row![name, create].align_y(Center)];
    container(container(content).width(Fill).style(look::panel)).padding([8, 0]).into()
}
