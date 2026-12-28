//! The player: a video with everything that is on top of it.

use std::time::Duration;

use curiosa_core::{CallError, l10n, quality_menu};
use curiosa_video::{State, video};
use iced::widget::{
    button, center, column, container, mouse_area, opaque, row, slider, space, stack, text,
};
use iced::{Center, Color, Fill, Theme, mouse, padding};

use crate::look::{self, Icon};
use crate::watch::{BAR, Details, Message, Player, SPEEDS, Watch};
use crate::{Element, words};

/// How long the controls stay after the mouse moved.
const SHOWN: Duration = Duration::from_millis(2500);
/// How high they are.
const HEIGHT: f32 = 74.0;

fn watch(message: Message) -> crate::Message {
    crate::Message::Watch(message)
}

fn white(_: &Theme) -> Color {
    Color::WHITE
}

/// White words that turn pink under the mouse.
fn over_video(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = look::plain(theme, status);
    if matches!(status, button::Status::Active) {
        style.text_color = Color::WHITE;
    }
    style
}

fn words_button<'a>(words: String, message: Message) -> look::Button<'a> {
    button(container(text(words)).center_y(Fill))
        .height(look::HEIGHT)
        .padding(0)
        .style(over_video)
        .on_press(watch(message))
}

/// How wide the video in the corner is.
const CORNER: f32 = 340.0;
const CORNER_SPACE: f32 = 20.0;
/// Pages can scroll by this much more, so that the corner hides nothing.
pub const CORNER_HEIGHT: f32 = CORNER * 9.0 / 16.0 + 64.0 + 2.0 * CORNER_SPACE;

impl Watch {
    /// Why there is no video.
    fn why_not(&self) -> Option<String> {
        match &self.details {
            Details::Failed(error) => Some(words::error(&self.site_name, error)),
            Details::Ready(details) => match &details.media {
                Err(error) => Some(words::error(&self.site_name, &CallError::Site(error.clone()))),
                Ok(_) => self.problem.clone(),
            },
            Details::Loading(_) => None,
        }
    }

    /// The video with everything that is on top of it.
    pub fn player(&self, fullscreen: bool) -> Element<'_> {
        let black = |content: Element<'static>| {
            center(content)
                .padding(20)
                .style(|_| container::background(Color::BLACK).color(Color::WHITE))
        };
        if self.player.is_none()
            && let Some(why) = self.why_not()
        {
            let (heading, more) = words::split(&why);
            let heading = text(heading.to_owned()).size(26).font(look::BOLD).line_height(1.15);
            let more = (!more.is_empty()).then(|| text(more.to_owned()).size(18).center());
            let retry = look::filled(l10n().try_again(), look::BOLD)
                .style(look::primary)
                .on_press(crate::Message::Reload);
            let content = column![heading.center(), more, retry].spacing(18).align_x(Center);
            return black(content.max_width(520).into()).into();
        }
        if self.player.is_none() && self.is_hidden() {
            let why = l10n().hidden_ai_video();
            let (heading, more) = words::split(&why);
            let watch = look::filled(l10n().watch_anyway(), look::BOLD)
                .style(look::primary)
                .on_press(watch(Message::WatchAnyway));
            let heading = text(heading.to_owned()).size(26).font(look::BOLD).line_height(1.15);
            let content = column![heading, text(more.to_owned()).size(18).center(), watch];
            return black(content.spacing(18).align_x(Center).max_width(520).into()).into();
        }
        let Some(player) = &self.player else { return black(text(l10n().loading()).into()).into() };

        let state = player.video.state();
        let playing = matches!(state, State::Playing | State::Buffering);
        let show = !playing || self.menu_open || self.moved.elapsed() < SHOWN;
        let press = if self.menu_open { Message::ToggleMenu } else { Message::TogglePlay };
        let surface = mouse_area(space().width(Fill).height(Fill))
            .on_press(watch(press))
            .on_double_click(crate::Message::Fullscreen)
            .interaction(if fullscreen && !show {
                mouse::Interaction::Hidden
            } else {
                mouse::Interaction::Idle
            });
        let waiting = matches!(state, State::Loading | State::Buffering)
            .then(|| center(text(l10n().loading()).color(Color::WHITE)));
        let title = (fullscreen && show).then(|| {
            let creator = self.item.as_ref().and_then(|item| item.creator.as_ref());
            let creator = creator.map(|creator| text(&creator.name));
            let title = text(self.title()).size(24).font(look::BOLD).line_height(1.2);
            container(column![title, creator]).padding([14, 24]).width(Fill).style(look::over_video)
        });
        let carried = self.playback.carried().map(|from| {
            let words = text(l10n().continued_from(words::time(from)));
            let start =
                button(container(text(l10n().start_over()).font(look::BOLD)).center_y(Fill))
                    .height(look::HEIGHT)
                    .padding(0)
                    .style(look::link)
                    .on_press(watch(Message::StartOver));
            let content = row![words, start].spacing(18).align_y(Center);
            opaque(container(content).padding([4, 14]).style(look::over_video))
        });
        let menu = self.menu_open.then(|| opaque(self.menu(player)));
        // It stays where it is when the controls go away.
        let above = row![carried, space::horizontal(), menu]
            .align_y(iced::Bottom)
            .padding(padding::horizontal(18).bottom(18));
        let controls: Element<'_> = if show {
            opaque(self.controls(player, playing, fullscreen))
        } else {
            space().height(HEIGHT).into()
        };
        let layers = stack![video(&player.video)].push(waiting).push(surface).push(column![
            title,
            space::vertical(),
            above,
            controls
        ]);
        mouse_area(layers).on_move(|_| watch(Message::MouseMoved)).into()
    }

    fn controls<'a>(&'a self, player: &'a Player, playing: bool, fullscreen: bool) -> Element<'a> {
        let video = &player.video;
        let duration = video.duration().unwrap_or_default();
        let position = self.playback.position().min(duration.max(self.playback.position()));
        let end = duration.as_secs_f64().max(0.1);
        let seek = slider(0.0..=end, position.as_secs_f64(), |to| watch(Message::Seek(to)))
            .step(0.1)
            .height(16)
            .style(look::seek_slider);

        let play = if playing { Icon::Pause } else { Icon::Play };
        let play = look::icon_button(play, 24.0, white).on_press(watch(Message::TogglePlay));
        let next = self
            .has_next
            .then(|| look::icon_button(Icon::SkipNext, 24.0, white).on_press(crate::Message::Next));
        let time = text(format!("{} / {}", words::time(position), words::time(duration)));
        let mute = if video.muted() { Icon::Mute } else { Icon::Volume };
        let mute = look::icon_button(mute, 22.0, white).on_press(watch(Message::ToggleMute));
        let volume = if video.muted() { 0.0 } else { video.volume() };
        let volume = slider(0.0..=1.0, volume, |to| watch(Message::Volume(to)))
            .step(0.01)
            .width(80)
            .style(look::volume_slider);

        let subtitles = (!video.subtitle_tracks().is_empty()).then(|| {
            let on = video.subtitles().is_some();
            let shown = if on { l10n().subtitles_on() } else { l10n().subtitles_off() };
            words_button(shown, Message::ToggleMenu)
        });
        // There is no space beside a short.
        let compact = self.is_short && !fullscreen;
        let volume = (!compact).then_some(volume);
        let speed = words_button(l10n().speed_times(video.speed()), Message::ToggleMenu);
        let speed = (!compact).then_some(speed);
        let quality = quality_menu(self.streams()).into_iter();
        let quality = quality.filter(|choice| Some(choice.stream) == player.stream);
        // What it chose by itself.
        let height = video.size().map_or(0, |(_, height)| height);
        let mut quality = quality.map(|choice| choice.now(height));
        let from_file = player.stream.is_none();
        let other = || if from_file { l10n().downloaded() } else { l10n().quality() };
        let quality = words_button(quality.next().unwrap_or_else(other), Message::ToggleMenu);
        let full = if fullscreen { Icon::LeaveFullscreen } else { Icon::Fullscreen };
        let full = look::icon_button(full, 22.0, white).on_press(crate::Message::Fullscreen);
        let buttons = row![play, next, time, mute, volume, space::horizontal()]
            .push(subtitles.filter(|_| !compact))
            .push(speed)
            .push(quality)
            .push(full);
        container(column![seek, buttons.spacing(18).align_y(Center)])
            .padding(padding::horizontal(18).top(6))
            .width(Fill)
            .height(HEIGHT)
            .style(look::over_video)
            .into()
    }

    /// Quality, speed and subtitles.
    fn menu<'a>(&'a self, player: &'a Player) -> Element<'a> {
        let video = &player.video;
        let column_of = |title: String, choices: Vec<(String, bool, Message)>| {
            let choices = choices.into_iter().map(|(words, chosen, message)| {
                let font = if chosen { look::BOLD } else { look::FONT };
                button(container(text(words).font(font)).center_y(Fill))
                    .width(Fill)
                    .height(36)
                    .padding(0)
                    .style(if chosen { look::link } else { over_video })
                    .on_press(watch(message))
                    .into()
            });
            let title = text(title).style(text::secondary);
            column![title].extend(choices).width(132)
        };
        let streams = quality_menu(self.streams()).into_iter();
        let quality = streams.map(|choice| {
            let chosen = Some(choice.stream) == player.stream;
            (choice.name, chosen, Message::Quality(Some(choice.stream)))
        });
        let file = (l10n().downloaded(), player.stream.is_none(), Message::Quality(None));
        let quality = self.file.is_some().then_some(file).into_iter().chain(quality);
        let speeds = SPEEDS.into_iter();
        let speeds = speeds.map(|speed| {
            (l10n().speed_times(speed), speed == video.speed(), Message::Speed(speed))
        });
        let tracks = video.subtitle_tracks();
        let subtitles = (!tracks.is_empty()).then(|| {
            let shown = video.subtitles();
            let off = (l10n().off(), shown.is_none(), Message::Subtitles(None));
            let tracks = tracks.into_iter().map(|track| {
                let name = track.title.or(track.language).unwrap_or_else(|| l10n().on());
                let chosen = shown.as_ref() == Some(&track.id);
                (name, chosen, Message::Subtitles(Some(track.id)))
            });
            column_of(l10n().subtitles(), std::iter::once(off).chain(tracks).collect())
        });
        let content = row![column_of(l10n().quality(), quality.collect())]
            .push(column_of(l10n().speed(), speeds.collect()))
            .push(subtitles);
        container(content.spacing(26))
            .padding([14, 18])
            .style(|_| container::background(Color::BLACK.scale_alpha(0.82)).color(Color::WHITE))
            .into()
    }

    /// Whether the page is scrolled so far that a bar has the video. Its height is the one on the
    /// page.
    pub fn shows_bar(&self, height: f32) -> bool {
        self.player.is_some() && self.scroll > height - BAR
    }

    /// A small video in the corner of other pages.
    pub fn corner(&self) -> Option<Element<'_>> {
        let player = self.player.as_ref()?;
        let playing = matches!(player.video.state(), State::Playing | State::Buffering);
        let button = |icon, message| {
            look::icon_button(icon, 24.0, |theme| theme.palette().text).on_press(message)
        };
        let play = if playing { Icon::Pause } else { Icon::Play };
        let play = button(play, watch(Message::TogglePlay));
        let next = self.has_next.then(|| button(Icon::SkipNext, crate::Message::Next));
        let close = button(Icon::Close, crate::Message::StopPlaying);
        let title = text(self.title()).font(look::BOLD).wrapping(text::Wrapping::None);
        let creator = self.item.as_ref().and_then(|item| item.creator.as_ref());
        let creator = creator.map(|creator| {
            text(&creator.name).style(text::secondary).wrapping(text::Wrapping::None)
        });
        let about = container(column![title, creator]).width(Fill).clip(true);
        let part = player.video.duration().map_or(0.0, |duration| {
            self.playback.position().as_secs_f32() / duration.as_secs_f32().max(1.0)
        });
        let below = row![about].push(play).push(next).push(close).spacing(10).align_y(Center);
        let content = column![
            container(video(&player.video)).height(CORNER * 9.0 / 16.0),
            look::progress(part),
            container(below).padding(padding::vertical(8).left(14).right(12)),
        ];
        let content = container(content).width(CORNER).style(look::panel);
        let content = mouse_area(content)
            .on_press(crate::Message::ShowPlaying)
            .interaction(mouse::Interaction::Pointer);
        // Nothing of the page behind it reacts to the mouse there.
        let content = container(iced::widget::opaque(content)).padding(CORNER_SPACE);
        Some(content.align_right(Fill).align_bottom(Fill).into())
    }

    /// A small video that stays above the rest of the page.
    pub fn bar(&self) -> Option<Element<'_>> {
        let player = self.player.as_ref()?;
        let playing = matches!(player.video.state(), State::Playing | State::Buffering);
        let creator = self.item.as_ref().and_then(|item| item.creator.as_ref());
        let facts = [
            creator.map(|creator| creator.name.clone()),
            Some(if playing { l10n().playing() } else { l10n().paused() }),
            player.video.duration().map(|duration| {
                l10n().position_of(words::time(self.playback.position()), words::time(duration))
            }),
        ];
        let facts = facts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let title = text(self.title()).size(19).font(look::BOLD).line_height(1.2);
        let title = title.wrapping(text::Wrapping::None);
        let about = column![container(title).clip(true), text(facts).style(text::secondary)];
        let play = if playing { Icon::Pause } else { Icon::Play };
        let play = look::icon_button(play, 26.0, |theme| theme.palette().text)
            .on_press(watch(Message::TogglePlay));
        let content =
            row![container(video(&player.video)).width(BAR * 16.0 / 9.0), about.width(Fill), play,];
        let content = content.spacing(16).align_y(Center).padding(padding::right(24));
        let content = container(content).height(BAR).width(Fill).style(look::panel);
        Some(mouse_area(content).on_press(crate::Message::ScrollUp).into())
    }
}
