//! Plays a file or URL, with controls on top of the video. The second one can be for subtitles.
//!
//! `cargo run --release --example player -- video.mp4 subtitles.srt`
//!
//! Some servers only send a video to their own site. `REFERER=https://… cargo run …` helps there.
//! Set `CURIOSA_RGB_FOR_BT709=1` to try the library's GPU color conversion, and `CURIOSA_UNTAGGED_HD=1` to
//! use it for untagged video too.

use std::time::Duration;

use curiosa_video::{Element, Event, State, SubtitleTrack, Video, video};
use iced::widget::{button, center, column, container, row, slider, space, stack, text};
use iced::{Color, Fill, Subscription, Theme, theme, window};

struct Player {
    video: Video,
    position: Duration,
    status: String,
}

#[derive(Debug, Clone)]
enum Message {
    Video(Event),
    Tick,
    TogglePlay,
    Seek(f64),
    Volume(f64),
    Speed(f64),
    /// Shows the next subtitle track, or none after the last.
    Subtitles,
    Fullscreen,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let uri = |source: String| -> Result<_, Box<dyn std::error::Error>> {
        if source.contains("://") {
            return Ok(source);
        }
        let path = std::fs::canonicalize(source)?;
        Ok(gstreamer::glib::filename_to_uri(path, None)?.to_string())
    };
    let mut sources = std::env::args().skip(1);
    let video = uri(sources.next().ok_or("Give a file or URL to play")?)?;
    let subtitles = sources.next().map(uri).transpose()?;
    let referer = std::env::var("REFERER").ok();
    let is_set = |name| std::env::var(name).as_deref() == Ok("1");
    let rgb_for_bt709 = is_set("CURIOSA_RGB_FOR_BT709");
    let untagged = is_set("CURIOSA_UNTAGGED_HD");
    let load = move || {
        let mut builder =
            Video::builder(&video).rgb_for_bt709(rgb_for_bt709).bt709_for_untagged_hd(untagged);
        if let Some(subtitles) = &subtitles {
            builder = builder.subtitles(subtitles);
        }
        if let Some(referer) = &referer {
            builder = builder.header("Referer", referer);
        }
        builder.build()
    };
    // Shows a missing plugin before a window opens.
    drop(load()?);

    iced::application(
        move || {
            let video = load().expect("it just worked");
            video.play();
            Player { video, position: Duration::ZERO, status: "Loading".into() }
        },
        Player::update,
        Player::view,
    )
    .title("curiosa-video")
    .subscription(Player::subscription)
    .style(|_, theme: &Theme| theme::Style {
        background_color: Color::TRANSPARENT,
        ..theme::default(theme)
    })
    .window(window::Settings {
        transparent: true,
        // For rules about this window in the compositor's settings.
        platform_specific: window::settings::PlatformSpecific {
            application_id: "curiosa-video-demo".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run()?;
    Ok(())
}

impl Player {
    fn update(&mut self, message: Message) -> iced::Task<Message> {
        match message {
            Message::Video(event) => {
                println!("{event:?}, {:?} in {:?}", self.video.size(), self.video.memory());
                match event {
                    Event::State(state) => self.status = format!("{state:?}"),
                    Event::Error(error) | Event::SubtitlesFailed(error) => {
                        self.status = error.to_string();
                    }
                    _ => {}
                }
            }
            Message::Tick => self.position = self.video.position(),
            Message::TogglePlay => match self.video.state() {
                State::Playing | State::Buffering => self.video.pause(),
                _ => self.video.play(),
            },
            Message::Seek(position) => {
                self.position = Duration::from_secs_f64(position);
                self.video.seek(self.position);
            }
            Message::Volume(volume) => self.video.set_volume(volume),
            Message::Speed(speed) => self.video.set_speed(speed),
            Message::Subtitles => {
                let tracks = self.video.subtitle_tracks();
                let current = self.video.subtitles();
                let next = tracks.iter().position(|track| Some(&track.id) == current.as_ref());
                let next = tracks.get(next.map_or(0, |index| index + 1));
                self.video.set_subtitles(next.map(|track| track.id.as_str()));
                self.status = match next {
                    Some(SubtitleTrack { title, language, .. }) => {
                        let name = title.as_ref().or(language.as_ref());
                        format!("Subtitles: {}", name.map_or("unnamed", |name| name))
                    }
                    None => "No subtitles".into(),
                };
            }
            Message::Fullscreen => {
                return window::latest().and_then(|id| {
                    window::mode(id).then(move |mode| {
                        let mode = match mode {
                            window::Mode::Fullscreen => window::Mode::Windowed,
                            _ => window::Mode::Fullscreen,
                        };
                        window::set_mode(id, mode)
                    })
                });
            }
        }
        iced::Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            self.video.events().map(Message::Video),
            iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let duration = self.video.duration().unwrap_or_default().as_secs_f64();
        let paused = !matches!(self.video.state(), State::Playing | State::Buffering);
        let controls = row![
            button(if paused { "Play" } else { "Pause" }).on_press(Message::TogglePlay),
            slider(0.0..=duration.max(0.1), self.position.as_secs_f64(), Message::Seek).step(0.1),
            text!("{:.0} / {duration:.0} s", self.position.as_secs_f64()),
            slider(0.0..=1.0, self.video.volume(), Message::Volume).step(0.01).width(100),
            slider(0.25..=2.0, self.video.speed(), Message::Speed).step(0.25).width(100),
            text!("{}×", self.video.speed()),
            button("Subtitles").on_press(Message::Subtitles),
            button("Fullscreen").on_press(Message::Fullscreen),
        ]
        .spacing(10)
        .align_y(iced::Center);

        let bar = container(column![text(&self.status), controls].spacing(5))
            .padding(10)
            .width(Fill)
            .style(|_| {
                container::background(Color::from_rgba(0.0, 0.0, 0.0, 0.6)).color(Color::WHITE)
            });
        stack![center(video(&self.video)), column![space::vertical(), bar]].into()
    }
}
