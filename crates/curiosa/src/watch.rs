//! The page of a video, with the player.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::CallError;
use curiosa_core::types::{self, Codec, Quality, Stream, VideoItem};
use curiosa_video::{Event, State, SubtitleTrack, Video, video};
use iced::widget::{
    button, center, column, container, mouse_area, opaque, pick_list, row, slider, space, stack,
    text,
};
use iced::{Center, Color, Fill, Subscription, Task, mouse, task};

use crate::card::{self, Card};
use crate::pictures::Pictures;
use crate::source::Source;
use crate::{Element, words};

/// How long the controls stay after the mouse moved.
const CONTROLS: Duration = Duration::from_millis(2500);
const SPEEDS: [Speed; 7] =
    [Speed(0.5), Speed(0.75), Speed(1.0), Speed(1.25), Speed(1.5), Speed(1.75), Speed(2.0)];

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
    MenuOpen(bool),
    TogglePlay,
    Seek(f64),
    /// Goes this many seconds forward, or back.
    Skip(f64),
    Volume(f64),
    ToggleMute,
    Speed(Speed),
    Quality(Choice),
    Subtitles(Subtitles),
}

pub struct Watch {
    pub id: u64,
    pub scroll: f32,
    site: String,
    site_name: String,
    /// Known before the details, if the video was in a list.
    item: Option<VideoItem>,
    details: Details,
    related: Vec<Arc<Card>>,
    player: Option<Player>,
    /// Where to start, and later where the video is.
    position: Duration,
    /// Why nothing plays.
    problem: Option<String>,
    moved: Instant,
    menu_open: bool,
}

enum Details {
    /// Loading stops when this is dropped.
    Loading(#[allow(dead_code, reason = "it is only dropped")] task::Handle),
    Ready(Arc<types::Video>),
    Failed(Arc<CallError>),
}

struct Player {
    video: Video,
    stream: usize,
    /// Whether there was a picture.
    worked: bool,
}

impl Watch {
    pub fn new(
        id: u64,
        site: (String, String),
        video: &str,
        item: Option<VideoItem>,
        source: &dyn Source,
    ) -> (Self, Task<crate::Message>) {
        let (details, task) = load(id, &site.0, video, source);
        let watch = Self {
            id,
            scroll: 0.0,
            site: site.0,
            site_name: site.1,
            item,
            details,
            related: vec![],
            player: None,
            position: Duration::ZERO,
            problem: None,
            moved: Instant::now(),
            menu_open: false,
        };
        (watch, task)
    }

    /// Loads everything again, because the addresses of the streams expire. It continues where it
    /// was.
    pub fn reload(&mut self, video: &str, source: &dyn Source) -> Task<crate::Message> {
        self.stop();
        self.problem = None;
        let (details, task) = load(self.id, &self.site, video, source);
        self.details = details;
        task
    }

    /// Closes the video, but remembers where it was.
    pub fn stop(&mut self) {
        self.player = None;
        self.menu_open = false;
    }

    /// Takes the result of loading the details, and starts the video.
    pub fn loaded(&mut self, result: Result<Arc<types::Video>, Arc<CallError>>, sound: Sound) {
        let details = match result {
            Ok(details) => details,
            Err(error) => {
                log::info!("{}: {}", self.site, words::error(&self.site_name, &error));
                self.details = Details::Failed(error);
                return;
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
        let related = details.related.iter().map(|item| {
            let (site, site_name) = (self.site.clone(), self.site_name.clone());
            Arc::new(Card { site, site_name, item: item.clone() })
        });
        self.related = related.collect();
        self.item = Some(details.item.clone());
        self.details = Details::Ready(details);
        self.play(0, sound);
    }

    fn streams(&self) -> &[Stream] {
        match &self.details {
            Details::Ready(details) => details.media.as_ref().map_or(&[], |media| &media.streams),
            _ => &[],
        }
    }

    fn play(&mut self, index: usize, sound: Sound) {
        let speed = self.player.as_ref().map(|player| player.video.speed());
        // The old one has to stop first.
        self.stop();
        self.problem = None;
        let Details::Ready(details) = &self.details else { return };
        let Ok(media) = &details.media else { return };
        let Some(stream) = media.streams.get(index) else { return };

        let mut builder = Video::builder(&stream.url);
        for header in &stream.headers {
            builder = builder.header(&header.name, &header.value);
        }
        // The video crate takes one file.
        if let Some(subtitle) = media.subtitles.first() {
            builder = builder.subtitles(&subtitle.url);
        }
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
        self.player = Some(Player { video, stream: index, worked: false });
    }

    pub fn update(&mut self, message: Message, sound: &mut Sound) {
        let Some(player) = &mut self.player else { return };
        let video = &player.video;
        match message {
            Message::Video(Event::State(state)) => {
                player.worked |= matches!(state, State::Playing | State::Paused);
                let (index, size, memory) = (player.stream, video.size(), video.memory());
                log::info!("{}: stream {index} is {state:?}, {size:?}, {memory:?}", self.site);
            }
            Message::Video(Event::Error(error)) => {
                log::warn!("{}: stream {}: {error}", self.site, player.stream);
                let next = player.stream + 1;
                // Perhaps this one is not for us, so try the next best.
                if !player.worked && next < self.streams().len() {
                    self.play(next, *sound);
                } else {
                    self.stop();
                    self.problem = Some(words::playback(&error));
                }
            }
            Message::Video(_) => {}
            Message::Tick => {
                // Before there is a picture, it can still be 0 instead of where it starts.
                if player.worked {
                    let before = std::mem::replace(&mut self.position, video.position());
                    if before.as_secs() / 5 != self.position.as_secs() / 5 {
                        let size = video.size();
                        log::info!("{}: at {} s, {size:?}", self.site, self.position.as_secs());
                    }
                }
            }
            Message::MouseMoved => self.moved = Instant::now(),
            Message::MenuOpen(open) => {
                self.menu_open = open;
                self.moved = Instant::now();
            }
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
            Message::Speed(Speed(speed)) => {
                video.set_speed(speed);
                self.menu_open = false;
            }
            Message::Quality(choice) => self.play(choice.stream, *sound),
            Message::Subtitles(subtitles) => {
                video.set_subtitles(subtitles.id.as_deref());
                self.menu_open = false;
            }
        }
    }

    fn seek(&mut self, seconds: f64) {
        let Some(player) = &self.player else { return };
        let end = player.video.duration().unwrap_or(Duration::MAX);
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

    fn title(&self) -> &str {
        self.item.as_ref().map_or("", |item| &item.title)
    }

    pub fn view<'a>(&'a self, width: f32, height: f32, pictures: &'a Pictures) -> Element<'a> {
        // Leaves some space, so that one sees that there is more below.
        let height = (width * 9.0 / 16.0).min(height * 0.8).max(200.0);
        let mut content = column![
            container(self.player(false)).height(height),
            text(self.title()).size(22),
            text(
                self.item
                    .as_ref()
                    .map(|item| words::facts(&self.site_name, item))
                    .unwrap_or_default()
            )
            .style(text::secondary),
        ]
        .spacing(12);
        let Details::Ready(details) = &self.details else { return content.into() };

        let small = |words: &'a str, message| {
            button(text(words).size(13))
                .padding([3, 8])
                .style(button::secondary)
                .on_press(message)
                .into()
        };
        // The uploader is often one of the performers.
        let uploader = details.item.creator.iter();
        let others = details.performers.iter();
        let others =
            others.filter(|who| details.item.creator.as_ref().is_none_or(|c| c.id != who.id));
        let mut people = uploader.chain(others).peekable();
        if people.peek().is_some() {
            let people = people.map(|who| {
                let (site, id, name) = (self.site.clone(), who.id.clone(), who.name.clone());
                small(&who.name, crate::Message::Creator(site, id, name))
            });
            content = content.push(row(people).spacing(6).wrap().vertical_spacing(6));
        }
        if !details.tags.is_empty() {
            let tags = details.tags.iter();
            let tags = tags.map(|tag| small(tag, crate::Message::Search(tag.clone())));
            content = content.push(row(tags).spacing(6).wrap().vertical_spacing(6));
        }
        if let Some(description) = &details.description {
            content = content.push(text(description));
        }
        let copy = crate::Message::Copy(details.url.clone());
        content = content.push(button("Copy link").style(button::secondary).on_press(copy));
        if !self.related.is_empty() {
            content = content.push(text("Related").size(18));
            content = content.push(card::grid(&self.related, width, pictures));
        }
        content.into()
    }

    /// The video with everything that is on top of it.
    pub fn player(&self, fullscreen: bool) -> Element<'_> {
        let problem = match &self.details {
            Details::Failed(error) => Some(words::error(&self.site_name, error)),
            Details::Ready(details) => match &details.media {
                Err(error) => Some(words::error(&self.site_name, &CallError::Site(error.clone()))),
                Ok(_) => self.problem.clone(),
            },
            Details::Loading(_) => None,
        };
        let black = |content: Element<'static>| {
            center(content)
                .padding(20)
                .style(|_| container::background(Color::BLACK).color(Color::WHITE))
        };
        if let Some(problem) = problem {
            let retry = button("Try again").on_press(crate::Message::Reload);
            let content = column![text(problem).center(), retry].spacing(15).align_x(Center);
            return black(content.into()).into();
        }
        let Some(player) = &self.player else { return black(text("Loading…").into()).into() };

        let state = player.video.state();
        let playing = matches!(state, State::Playing | State::Buffering);
        let show = !playing || self.menu_open || self.moved.elapsed() < CONTROLS;
        let hidden = fullscreen && !show;
        let surface = mouse_area(space().width(Fill).height(Fill))
            .on_press(crate::Message::Watch(Message::TogglePlay))
            .on_double_click(crate::Message::Fullscreen)
            .interaction(if hidden {
                mouse::Interaction::Hidden
            } else {
                mouse::Interaction::Idle
            });
        let waiting = matches!(state, State::Loading | State::Buffering)
            .then(|| center(text("Loading…").color(Color::WHITE)));
        let controls = show.then(|| {
            let controls =
                self.controls(player, playing, fullscreen).map(|message| match message {
                    Control::Watch(message) => crate::Message::Watch(message),
                    Control::Fullscreen => crate::Message::Fullscreen,
                });
            column![space::vertical(), opaque(controls)]
        });
        let layers = stack![video(&player.video)].push(waiting).push(surface).push(controls);
        mouse_area(layers).on_move(|_| crate::Message::Watch(Message::MouseMoved)).into()
    }

    fn controls<'a>(
        &'a self,
        player: &'a Player,
        playing: bool,
        fullscreen: bool,
    ) -> curiosa_video::Element<'a, Control> {
        let video = &player.video;
        let watch = Control::Watch;
        let duration = video.duration().unwrap_or_default();
        let position = self.position.min(duration.max(self.position));
        let seek =
            slider(0.0..=duration.as_secs_f64().max(0.1), position.as_secs_f64(), move |to| {
                watch(Message::Seek(to))
            });
        let small = |label| button(text(label).size(14)).padding([4, 8]).style(button::secondary);
        let mute = if video.muted() { "Unmute" } else { "Mute" };
        let volume = if video.muted() { 0.0 } else { video.volume() };
        let volume = slider(0.0..=1.0, volume, move |to| watch(Message::Volume(to)));

        let choices = choices(self.streams());
        let chosen = choice(self.streams(), player.stream);
        let quality = pick_list(choices, chosen, move |choice| watch(Message::Quality(choice)))
            .on_open(watch(Message::MenuOpen(true)))
            .on_close(watch(Message::MenuOpen(false)))
            .text_size(14)
            .padding([4, 8]);
        let speed = Some(Speed(video.speed()));
        let speed = pick_list(SPEEDS, speed, move |speed| watch(Message::Speed(speed)))
            .on_open(watch(Message::MenuOpen(true)))
            .on_close(watch(Message::MenuOpen(false)))
            .text_size(14)
            .padding([4, 8]);
        let tracks = video.subtitle_tracks();
        let subtitles = (!tracks.is_empty()).then(|| {
            let shown = video.subtitles();
            let choices: Vec<_> = std::iter::once(Subtitles::none())
                .chain(tracks.iter().map(Subtitles::of))
                .collect();
            let chosen = choices.iter().find(|choice| choice.id == shown).cloned();
            pick_list(choices, chosen, move |choice| watch(Message::Subtitles(choice)))
                .on_open(watch(Message::MenuOpen(true)))
                .on_close(watch(Message::MenuOpen(false)))
                .text_size(14)
                .padding([4, 8])
        });
        let time = format!("{} / {}", words::time(position), words::time(duration));
        let buttons = row![
            small(if playing { "Pause" } else { "Play" }).on_press(watch(Message::TogglePlay)),
            text(time).size(14),
            space::horizontal(),
            small(mute).on_press(watch(Message::ToggleMute)),
            volume.step(0.01).width(90),
        ]
        .push(subtitles)
        .push(speed)
        .push(quality)
        .push(
            small(if fullscreen { "Exit fullscreen" } else { "Fullscreen" })
                .on_press(Control::Fullscreen),
        );
        container(column![seek.step(0.1), buttons.spacing(8).align_y(Center)].spacing(6))
            .padding(10)
            .width(Fill)
            .style(|_| {
                container::background(Color::from_rgba(0.0, 0.0, 0.0, 0.6)).color(Color::WHITE)
            })
            .into()
    }
}

#[derive(Debug, Clone)]
enum Control {
    Watch(Message),
    Fullscreen,
}

fn load(id: u64, site: &str, video: &str, source: &dyn Source) -> (Details, Task<crate::Message>) {
    let task = Task::perform(source.video(site, video), move |result| {
        crate::Message::Details(id, result.map(Arc::new).map_err(Arc::new))
    });
    let (task, handle) = task.abortable();
    (Details::Loading(handle.abort_on_drop()), task)
}

/// A stream in the quality menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    stream: usize,
    name: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

fn choice(streams: &[Stream], index: usize) -> Option<Choice> {
    let stream = streams.get(index)?;
    let mut name = match stream.quality {
        Quality::Adaptive => "Automatic".to_owned(),
        Quality::Height(height) => format!("{height}p"),
    };
    if streams.iter().filter(|other| other.quality == stream.quality).count() > 1 {
        name += match stream.codec {
            Some(Codec::H264) => " H.264",
            Some(Codec::H265) => " H.265",
            Some(Codec::Vp9) => " VP9",
            Some(Codec::Av1) => " AV1",
            None => "",
        };
    }
    Some(Choice { stream: index, name })
}

/// Automatic first, and then the best quality. If several look the same, only the one that we prefer.
fn choices(streams: &[Stream]) -> Vec<Choice> {
    let mut indexes: Vec<_> = (0..streams.len()).collect();
    indexes.sort_by_key(|&index| match streams[index].quality {
        Quality::Adaptive => std::cmp::Reverse(u32::MAX),
        Quality::Height(height) => std::cmp::Reverse(height),
    });
    let mut choices: Vec<Choice> = Vec::new();
    for choice in indexes.into_iter().filter_map(|index| choice(streams, index)) {
        if !choices.iter().any(|other| other.name == choice.name) {
            choices.push(choice);
        }
    }
    choices
}

/// A speed, where 1.0 is normal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speed(f64);

impl fmt::Display for Speed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}×", self.0)
    }
}

/// Subtitles in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtitles {
    id: Option<String>,
    name: String,
}

impl Subtitles {
    fn none() -> Self {
        Self { id: None, name: "No subtitles".into() }
    }

    fn of(track: &SubtitleTrack) -> Self {
        let name = track.title.as_ref().or(track.language.as_ref());
        let name = name.map_or_else(|| "Subtitles".into(), Clone::clone);
        Self { id: Some(track.id.clone()), name }
    }
}

impl fmt::Display for Subtitles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

#[cfg(test)]
mod tests {
    use curiosa_core::types::Protocol;

    use super::*;

    #[test]
    fn quality_menu() {
        let stream = |quality, codec| Stream {
            url: String::new(),
            protocol: Protocol::Hls,
            quality,
            codec,
            headers: vec![],
        };
        let streams = [
            stream(Quality::Adaptive, Some(Codec::Av1)),
            stream(Quality::Height(480), Some(Codec::H264)),
            stream(Quality::Height(720), Some(Codec::H264)),
            stream(Quality::Height(720), Some(Codec::H264)),
            stream(Quality::Adaptive, Some(Codec::H264)),
        ];
        let choices = choices(&streams);
        let found: Vec<_> = choices.iter().map(|c| (c.stream, c.name.as_str())).collect();
        let expected =
            [(0, "Automatic AV1"), (4, "Automatic H.264"), (2, "720p H.264"), (1, "480p")];
        assert_eq!(found, expected);
    }
}
