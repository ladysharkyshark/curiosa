//! The apps for the tests in `main.rs`, and the videos that they play.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use curiosa_video::{Element, ErrorKind, Event, State, Video, video};
use gstreamer as gst;
use gstreamer::prelude::*;
use iced::widget::{center, column, container, row, scrollable, space, stack};
use iced::{Color, Fill, Subscription, Task, Theme, theme, window};

const GREEN: Color = Color::from_rgb(0.0, 1.0, 0.0);
const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
const BLUE: Color = Color::from_rgb(0.0, 0.0, 1.0);

pub fn make_videos(folder: &Path) {
    gst::init().unwrap();
    let line = |second, text| format!("1\n00:00:0{second},000 --> 00:00:0{second},900\n{text}\n\n");
    let english = line(1, "<i>Hello</i> & you") + &line(3, "Bye");
    std::fs::write(folder.join("en.srt"), english).unwrap();
    std::fs::write(folder.join("de.srt"), line(1, "Hallo") + &line(5, "Tschüss")).unwrap();

    // 10 seconds of a green picture, with a quiet tone. The muxer takes from its inputs in turn, so
    // the queues must never be full.
    let queue = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=0";
    let green = |muxer, file| {
        format!(
            "videotestsrc pattern=green num-buffers=300 ! video/x-raw,width=320,height=240,\
             framerate=30/1 ! vp8enc deadline=1 keyframe-max-dist=30 ! {queue} ! {muxer} name=mux ! \
             filesink location={}/{file} \
             audiotestsrc volume=0.01 num-buffers=500 samplesperbuffer=960 ! \
             audio/x-raw,rate=48000 ! opusenc ! {queue} ! mux. ",
            folder.display()
        )
    };
    let track = |language| {
        format!(
            "filesrc location={}/{language}.srt ! subparse ! \
             taginject tags=language-code={language} ! {queue} ! mux. ",
            folder.display()
        )
    };
    make_video(&green("webmmux", "green.webm"));
    // Red above green.
    make_video(&format!(
        "videotestsrc pattern=green num-buffers=300 ! video/x-raw,width=320,height=120,\
         framerate=30/1 ! videobox top=-120 fill=red ! vp8enc deadline=1 keyframe-max-dist=30 ! \
         webmmux ! filesink location={}/halves.webm",
        folder.display()
    ));
    make_video(&(green("matroskamux", "subtitles.mkv") + &track("en") + &track("de")));
    // HLS with one part.
    make_video(&format!(
        "videotestsrc pattern=green num-buffers=150 ! video/x-raw,format=I420,width=320,\
         height=240,framerate=30/1 ! x265enc speed-preset=ultrafast ! h265parse ! mpegtsmux ! \
         filesink location={}/part.ts",
        folder.display()
    ));
    let playlist = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:5\n#EXTINF:5.0,\npart.ts\n\
                    #EXT-X-ENDLIST\n";
    std::fs::write(folder.join("video.m3u8"), playlist).unwrap();
    make_counted_hls(folder);
    // HDR10. This grey stands for the white of an ordinary picture: 203 of up to 10,000 cd/m².
    make_video(&format!(
        "videotestsrc pattern=solid-color foreground-color=0xff949494 num-buffers=150 ! \
         video/x-raw,format=I420_10LE,width=320,height=240,framerate=30/1,colorimetry=bt2100-pq ! \
         x265enc speed-preset=ultrafast \
         option-string=colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc ! \
         h265parse ! matroskamux ! filesink location={}/hdr.mkv",
        folder.display()
    ));
}

/// HLS with 3 seconds of green and 3 of blue, in the way of the sites: each part ends with an empty
/// packet that is counted.
fn make_counted_hls(folder: &Path) {
    let colour = |pattern| {
        format!(
            "videotestsrc pattern={pattern} num-buffers=90 ! video/x-raw,format=I420,width=320,\
             height=240,framerate=30/1 ! c. "
        )
    };
    make_video(&format!(
        "concat name=c ! openh264enc gop-size=90 ! h264parse ! hlssink2 target-duration=3 \
         playlist-length=0 max-files=0 playlist-location={folder}/counted.m3u8 \
         location={folder}/counted%d.ts {}{}",
        colour("green"),
        colour("blue"),
        folder = folder.display(),
    ));
    const PACKET: usize = 188;
    let mut count = 0;
    for part in 0..2 {
        let file = folder.join(format!("counted{part}.ts"));
        let mut data = std::fs::read(&file).unwrap();
        let id = |packet: &[u8]| u16::from_be_bytes([packet[1] & 0x1f, packet[2]]);
        // Almost all of it is the picture.
        let mut ids: Vec<_> =
            data.as_chunks::<PACKET>().0.iter().map(|packet| id(packet)).collect();
        ids.sort_unstable();
        let picture = ids[ids.len() / 2];
        let mut empty = [0xff; PACKET];
        empty[..6].copy_from_slice(&[0x47, (picture >> 8) as u8, picture as u8, 0x30, 183, 0]);
        data.extend(empty);
        for packet in
            data.as_chunks_mut::<PACKET>().0.iter_mut().filter(|packet| id(*packet) == picture)
        {
            packet[3] = packet[3] & 0xf0 | count;
            // Only packets with data count, even if there are 0 bytes of it.
            if packet[3] & 0x10 != 0 {
                count = (count + 1) % 16;
            }
        }
        std::fs::write(&file, data).unwrap();
    }
}

fn make_video(pipeline: &str) {
    let pipeline = gst::parse::launch(pipeline).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let message = pipeline
        .bus()
        .unwrap()
        .timed_pop_filtered(
            gst::ClockTime::from_seconds(60),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
        .expect("the pipeline hangs");
    assert_eq!(message.type_(), gst::MessageType::Eos, "{message:?}");
    pipeline.set_state(gst::State::Null).unwrap();
}

pub fn run(name: &str) {
    let result = match name {
        "picture" | "picture_rgb_opt_in" | "hdr" => app(|app| {
            let side = container(space()).width(Fill).height(Fill);
            row![
                stack![app.video(), center(colour_box(RED, 100.0))].width(Fill).height(Fill),
                side.style(|_| container::background(BLUE)),
            ]
            .into()
        }),
        "scrolled" => app(|app| {
            let page = column![
                container(app.video()).height(300),
                container(space()).width(Fill).height(1000).style(|_| container::background(BLUE)),
            ];
            let header = container(space()).width(Fill).height(100);
            stack![
                // Its background is drawn before the video, which has to be visible anyway.
                container(scrollable(page).id("page").width(Fill).height(Fill))
                    .style(|_| container::background(BLUE)),
                header.style(|_| container::background(RED)),
            ]
            .into()
        }),
        "cropped" => app(|app| {
            // In the middle of a page of blue. The video is 800 × 600, with 150 black pixels above
            // and below it.
            let blue = |width, height| {
                let style = |_: &_| container::background(BLUE);
                container(space()).width(width).height(height).style(style)
            };
            let video = container(app.video()).width(800).height(900);
            let page = column![
                blue(2400, 600),
                row![blue(800, 900), video, blue(800, 900)],
                blue(2400, 600),
            ];
            let bar = scrollable::Scrollbar::hidden;
            let direction = scrollable::Direction::Both { vertical: bar(), horizontal: bar() };
            scrollable(page).id("page").direction(direction).width(Fill).height(Fill).into()
        }),
        "hidden" => app(|app| if app.step == 1 { space().into() } else { app.video() }),
        "controls" | "retry" | "early_speed" => app(App::video),
        "slow_start" | "replay" => {
            slow::down(name);
            app(App::video)
        }
        "headers"
        | "login"
        | "missing_file"
        | "subtitles"
        | "subtitle_file"
        | "missing_subtitle_file" => app(App::video),
        "resize" => app(|app| {
            // A different size and place every time, including nothing at all.
            let (width, x, y) = (app.step * 37 % 800, app.step * 13 % 300, app.step * 7 % 200);
            column![
                space().height(y as f32),
                row![space().width(x as f32), container(app.video()).width(width as f32)]
            ]
            .into()
        }),
        "resize_while_loading" => app(|app| {
            let smaller = 50u32.saturating_sub(app.step) * 5;
            container(app.video()).width(800 - smaller).into()
        }),
        "create_and_drop" => app(App::video),
        "stuck" => {
            gst::init().unwrap();
            stuck::register();
            app(App::video)
        }
        "starts_later" | "exit_while_playing" | "awake" | "joined_hls" | "joined_hls_agent" => {
            app(App::video)
        }
        "compositor_dies" => app(App::video),
        "close_window" => close_window(),
        _ => panic!("there is no app {name}"),
    };
    // After the compositor died, Iced may or may not call it an error.
    if name != "compositor_dies" {
        result.unwrap();
    }
}

fn colour_box<'a>(colour: Color, size: f32) -> Element<'a, Message> {
    container(space()).width(size).height(size).style(move |_| container::background(colour)).into()
}

fn load() -> Video {
    let folder = std::env::var("CURIOSA_TEST_VIDEOS").unwrap();
    let uri = |file| format!("file://{folder}/{file}");
    let with_subtitles = |file| Video::builder(&uri("green.webm")).subtitles(&uri(file)).build();
    let video = match name().as_str() {
        "picture_rgb_opt_in" => Video::builder(&uri("green.webm")).rgb_for_bt709(true).build(),
        "missing_file" => Video::new(&uri("missing.webm")),
        "retry" => Video::new(&uri("later.webm")),
        name @ ("joined_hls" | "joined_hls_agent") => {
            // Two qualities that the site has in separate playlists, joined by the app.
            // Some servers refuse requests without any `User-Agent`.
            let agent = if name == "joined_hls" { "GStreamer " } else { USER_AGENT };
            let base = serve(folder.clone().into(), agent);
            let quality = |bandwidth, size| {
                format!(
                    "#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},RESOLUTION={size}\n\
                     {base}/counted.m3u8\n"
                )
            };
            let playlist = quality(100_000, "160x120") + &quality(200_000, "320x240");
            let playlist = gst::glib::base64_encode(format!("#EXTM3U\n{playlist}").as_bytes());
            let uri = format!("data:application/vnd.apple.mpegurl;base64,{playlist}");
            let video = Video::builder(&uri).header("Referer", REFERER);
            let own = name == "joined_hls_agent";
            if own { video.header("User-Agent", USER_AGENT) } else { video }.build()
        }
        "starts_later" => {
            let server = serve(folder.clone().into(), USER_AGENT);
            Video::builder(&format!("{server}/counted.m3u8"))
                .header("Referer", REFERER)
                .header("User-Agent", USER_AGENT)
                .build()
        }
        "headers" => {
            let server = serve(folder.clone().into(), USER_AGENT);
            Video::builder(&format!("{server}/video.m3u8"))
                .subtitles(&format!("{server}/en.srt"))
                .header("referer", "replaced")
                .header("Referer", REFERER)
                .header("User-Agent", USER_AGENT)
                .build()
        }
        "login" => {
            let server = serve(folder.clone().into(), USER_AGENT);
            Video::builder(&format!("{server}/green.webm"))
                // It would play from there, but that can be another server.
                .subtitles(&format!("{server}/moved/en.srt"))
                .header("Referer", REFERER)
                .header("User-Agent", USER_AGENT)
                .header("Authorization", LOGIN)
                .build()
        }
        "hdr" => Video::new(&uri("hdr.mkv")),
        "stuck" => Video::new("stuck://video"),
        "cropped" => Video::new(&uri("halves.webm")),
        "subtitles" => Video::new(&uri("subtitles.mkv")),
        // Dropping it while it loads must not hang.
        "create_and_drop" => with_subtitles("en.srt"),
        "subtitle_file" | "slow_start" => with_subtitles("en.srt"),
        "missing_subtitle_file" => with_subtitles("no.srt"),
        _ => Video::new(&uri("green.webm")),
    }
    .unwrap();
    if name() == "early_speed" {
        video.set_speed(5.0);
    }
    if name() == "starts_later" {
        video.seek(Duration::from_secs(4));
    }
    video.play();
    video
}

const REFERER: &str = "https://curiosa.example/";
const USER_AGENT: &str = "curiosa-test";
const LOGIN: &str = "Bearer made-up";

/// Serves the files in a folder over HTTP, but only to requests with exactly the right headers.
/// `agent` is the start of the `User-Agent`.
fn serve(folder: PathBuf, agent: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let request: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            // A connection that was opened in advance.
            let Some(first) = request.first() else { continue };
            let values = |wanted: &str| -> Vec<_> {
                let headers = request.iter().filter_map(|line| line.split_once(": "));
                let headers = headers.filter(|(name, _)| name.eq_ignore_ascii_case(wanted));
                headers.map(|(_, value)| value).collect()
            };
            let allowed = values("Referer") == [REFERER]
                && matches!(values("User-Agent")[..], [value] if value.starts_with(agent));
            let allowed = allowed && (name() != "login" || values("Authorization") == [LOGIN]);
            println!("{first}, allowed: {allowed}");
            let file = first.split(' ').nth(1).unwrap().trim_start_matches('/');
            if (&*name(), file) == ("starts_later", "counted1.ts") {
                std::thread::sleep(Duration::from_secs(2));
            }
            let (status, body) = if let Some(file) = file.strip_prefix("moved/") {
                (&*format!("301 Moved Permanently\r\nLocation: /{file}"), Vec::new())
            } else if allowed {
                ("200 OK", std::fs::read(folder.join(file)).unwrap())
            } else {
                ("403 Forbidden", Vec::new())
            };
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            // The player may stop reading early.
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
        }
    });
    format!("http://{address}")
}

fn name() -> String {
    std::env::var("CURIOSA_TEST_APP").unwrap()
}

struct App {
    // Dropped first, so that `Dropped` tells when this is done.
    video: Option<Video>,
    _dropped: Dropped,
    name: String,
    step: u32,
    /// The step in which the test paused the video.
    paused_at: Option<u32>,
    /// Whether the subtitles could not be loaded.
    failed: bool,
    /// How often the video ended.
    rounds: u32,
}

struct Dropped;

impl Drop for Dropped {
    fn drop(&mut self) {
        println!("dropped");
    }
}

#[derive(Debug, Clone)]
enum Message {
    Video(Event),
    Step,
}

fn app(view: fn(&App) -> Element<'_, Message>) -> iced::Result {
    // The app prints an error and exits by itself, so that Iced's loop cannot hide a panic.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hook(info);
        std::process::exit(101);
    }));
    iced::application(
        || App {
            video: Some(load()),
            _dropped: Dropped,
            name: name(),
            step: 0,
            paused_at: None,
            failed: false,
            rounds: 0,
        },
        App::update,
        view,
    )
    .subscription(App::subscription)
    .style(style)
    .window(window::Settings {
        transparent: true,
        // For window rules, when it runs on a real screen.
        platform_specific: window::settings::PlatformSpecific {
            application_id: "curiosa-video-demo".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}

fn style<T>(_: &T, theme: &Theme) -> theme::Style {
    theme::Style { background_color: Color::TRANSPARENT, ..theme::default(theme) }
}

impl App {
    fn video(&self) -> Element<'_, Message> {
        match &self.video {
            Some(content) => video(content).into(),
            None => space().into(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let step = match self.name.as_str() {
            "resize" | "resize_while_loading" | "cropped" => 10,
            "create_and_drop" => 150,
            "exit_while_playing" => 700,
            "hidden" => 3000,
            _ => 100,
        };
        Subscription::batch([
            iced::time::every(Duration::from_millis(step)).map(|_| Message::Step),
            self.video.as_ref().map_or_else(Subscription::none, Video::events).map(Message::Video),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Video(Event::State(State::Playing))
                if !["controls", "slow_start", "replay"].contains(&&*self.name)
                    && !self.name.contains("subtitle") =>
            {
                println!("playing");
                if self.name == "retry" {
                    return iced::exit();
                }
                if self.name == "scrolled" {
                    let offset = scrollable::AbsoluteOffset { x: 0.0, y: 50.0 };
                    return iced::widget::operation::scroll_to("page", offset);
                }
            }
            Message::Video(Event::Error(error)) if self.name == "retry" && self.step < 100 => {
                assert_eq!(error.kind(), ErrorKind::NotFound);
                // Now the file appears.
                let folder = std::env::var("CURIOSA_TEST_VIDEOS").unwrap();
                std::fs::copy(format!("{folder}/green.webm"), format!("{folder}/later.webm"))
                    .unwrap();
                self.video.as_ref().unwrap().play();
            }
            Message::Video(Event::State(State::Ended)) if self.name == "early_speed" => {
                // 10 seconds of video.
                assert!(self.step < 50, "{} steps", self.step);
                return iced::exit();
            }
            Message::Video(Event::Error(error)) => {
                assert_eq!(
                    (self.name.as_str(), error.kind()),
                    ("missing_file", ErrorKind::NotFound)
                );
                assert_eq!(self.video.as_ref().unwrap().state(), State::Failed);
            }
            Message::Video(Event::SubtitlesFailed(error)) if self.name == "headers" => {
                panic!("{error}");
            }
            Message::Video(Event::SubtitlesFailed(_)) if self.name == "login" => self.failed = true,
            Message::Video(_) if self.name == "slow_start" => {
                let video = self.video.as_ref().unwrap();
                if video.state() == State::Playing && !video.subtitle_tracks().is_empty() {
                    return iced::exit();
                }
            }
            Message::Video(Event::State(State::Ended)) if self.name == "replay" => {
                panic!("an end from before the seek");
            }
            Message::Video(event) if self.name.contains("subtitle") => {
                return self.subtitles(event);
            }
            Message::Video(event) if self.name == "controls" => return self.controls(event),
            Message::Video(_) => {}
            Message::Step => {
                self.step += 1;
                if self.paused_at.is_some_and(|step| self.step == step + 10) {
                    let video = self.video.as_ref().unwrap();
                    assert!(video.position() < Duration::from_millis(1500));
                    assert_eq!(video.subtitle().as_deref(), Some("Hello & you"));
                    video.play();
                }
                if self.name == "replay" {
                    return self.replay();
                }
                // The video plays without them.
                if self.failed && self.video.as_ref().unwrap().position() > Duration::from_secs(1) {
                    return iced::exit();
                }
                let position = self.video.as_ref().map_or(0.0, |v| v.position().as_secs_f64());
                if self.name.contains("subtitle") && (2.1..2.9).contains(&position) {
                    assert_eq!(self.video.as_ref().unwrap().subtitle(), None);
                }
                if self.name == "headers" && position > 0.5 {
                    let tracks = self.video.as_ref().unwrap().subtitle_tracks();
                    if !tracks.is_empty() {
                        return iced::exit();
                    }
                }
                if self.name.starts_with("joined_hls") && position >= 3.0 {
                    println!("second part");
                    if position > 4.0 {
                        self.video.as_ref().unwrap().pause();
                    }
                }
                if self.name == "cropped" {
                    return self.scroll();
                }
                match (self.name.as_str(), self.step) {
                    // By now, it has drawn this state.
                    ("missing_file", 10) => {
                        assert_eq!(self.video.as_ref().unwrap().state(), State::Failed);
                        println!("failed");
                    }
                    ("missing_file", 30) => return iced::exit(),
                    ("hidden", 1) => println!("hidden"),
                    ("hidden", 2) => println!("shown"),
                    ("resize", 500) | ("exit_while_playing", 2) => return iced::exit(),
                    ("resize_while_loading", 50) => println!("settled"),
                    ("create_and_drop", 1..=30) => {
                        // Sometimes there is no video in between.
                        self.video = (self.step % 3 != 0).then(load);
                    }
                    ("create_and_drop", _) => return iced::exit(),
                    ("stuck", 10) => {
                        assert!(stuck::started());
                        let start = Instant::now();
                        self.video = None;
                        let seconds = start.elapsed().as_secs_f32();
                        assert!((1.9..4.0).contains(&seconds), "{seconds} s");
                    }
                    ("awake", 50) => {
                        self.video.as_ref().unwrap().pause();
                        println!("paused");
                    }
                    ("stuck", 20) => return iced::exit(),
                    (_, 600) => panic!("too slow"),
                    _ => {}
                }
            }
        }
        Task::none()
    }

    /// Moves the page around, and stops at some places for long enough to look at them.
    fn scroll(&self) -> Task<Message> {
        let video = self.video.as_ref().unwrap();
        // Around the video, also until it is outside the window.
        let angle = f64::from(self.step) / 100.0 * std::f64::consts::TAU;
        let moving = (800.0 + angle.sin() * 800.0, 750.0 - angle.cos() * 750.0);
        let (x, y) = match self.step {
            ..200 => moving,
            200..500 => (800.0, 900.0),
            500..800 => (1000.0, 200.0),
            // From here on without new frames.
            800..1000 => moving,
            1000..1300 => (600.0, 1200.0),
            1300..1600 => (800.0, 100.0),
            _ => return iced::exit(),
        };
        match self.step {
            200 => println!("top"),
            500 => println!("left"),
            800 => video.pause(),
            1000 => println!("paused"),
            1300 => println!("only black"),
            _ => {}
        }
        let offset = scrollable::AbsoluteOffset { x: x as f32, y: y as f32 };
        iced::widget::operation::scroll_to("page", offset)
    }

    fn subtitles(&mut self, event: Event) -> Task<Message> {
        let video = self.video.as_ref().unwrap();
        println!("{event:?} at {:?}: {:?}", video.position(), video.subtitle());
        let tracks = video.subtitle_tracks();
        match event {
            Event::SubtitleTracks
                if self.name == "subtitles"
                    // These can arrive one by one.
                    && tracks.iter().filter_map(|t| t.language.as_deref()).eq(["en", "de"]) =>
            {
                assert_eq!(video.subtitle(), None);
                video.set_subtitles(Some(&tracks[0].id));
            }
            Event::SubtitleTracks if self.name == "subtitle_file" && tracks.len() == 1 => {
                video.set_subtitles(Some(&tracks[0].id));
            }
            Event::SubtitlesFailed(error) => {
                assert_eq!(self.name, "missing_subtitle_file");
                assert_eq!(error.kind(), ErrorKind::NotFound);
                self.failed = true;
            }
            // The position is not the end of the subtitle, and the subtitle stays.
            Event::State(State::Paused) if self.name == "subtitles" => {
                assert!(video.position() < Duration::from_millis(1500), "{:?}", video.position());
                assert_eq!(video.subtitle().as_deref(), Some("Hello & you"));
                self.paused_at = Some(self.step);
            }
            Event::Subtitle => match video.subtitle().as_deref() {
                Some("Hello & you") => {
                    println!("Hello & you");
                    if self.name == "subtitles" {
                        video.pause();
                    }
                }
                Some("Bye") if self.name == "subtitle_file" => return iced::exit(),
                Some("Bye") => video.set_subtitles(Some(&tracks[1].id)),
                Some("Tschüss") => {
                    // The other line of this track.
                    video.seek(Duration::from_millis(900));
                }
                Some("Hallo") => {
                    video.set_subtitles(None);
                    assert_eq!(video.subtitle(), None);
                    return iced::exit();
                }
                other => panic!("{other:?}"),
            },
            _ => {}
        }
        Task::none()
    }

    /// Goes back to the start in the moment when the video ends. That end must not count any more.
    fn replay(&mut self) -> Task<Message> {
        let video = self.video.as_ref().unwrap();
        // By the second time, a wrong end would have arrived.
        if slow::at_end() {
            self.rounds += 1;
            if self.rounds == 3 {
                return iced::exit();
            }
            video.seek(Duration::ZERO);
        } else if (0.5..5.0).contains(&video.position().as_secs_f64()) {
            video.seek(Duration::from_millis(9800));
        }
        Task::none()
    }

    /// Does the next thing after each change of the state.
    fn controls(&mut self, event: Event) -> Task<Message> {
        let video = self.video.as_ref().unwrap();
        let near = |seconds: f64| {
            let position = video.position().as_secs_f64();
            assert!((position - seconds).abs() < 0.5, "{position} instead of {seconds}");
        };
        println!("{event:?} at {:?}", video.position());
        match event {
            Event::NotSeekable => panic!("it is seekable"),
            Event::State(State::Playing) if video.speed() == 1.0 => {
                assert_eq!(video.size(), Some((320, 240)));
                assert!(video.memory().is_some());
                assert!((9.9..10.1).contains(&video.duration().unwrap().as_secs_f64()));
                video.set_volume(0.5);
                assert!((video.volume() - 0.5).abs() < 1e-6);
                video.set_muted(true);
                assert!(video.muted());
                video.pause();
            }
            Event::State(State::Paused) => {
                video.set_speed(2.0);
                // Only the last one counts.
                for second in [1, 8, 3, 9] {
                    video.seek(Duration::from_secs(second));
                    near(second as f64);
                }
                video.play();
            }
            Event::State(State::Playing) if video.speed() == 2.0 => near(9.0),
            Event::State(State::Ended) if video.speed() == 2.0 => {
                near(10.0);
                video.set_speed(4.0);
                video.play();
                near(0.0);
            }
            _ => {}
        }
        // Starting again worked.
        if video.speed() == 4.0 && video.state() == State::Ended && video.position().as_secs() > 5 {
            return iced::exit();
        }
        Task::none()
    }
}

/// Moves a playing video between windows, closing each one before or after the video leaves it.
fn close_window() -> iced::Result {
    #[derive(Default)]
    struct Windows {
        video: Option<Video>,
        open: Vec<window::Id>,
        step: u32,
    }

    #[derive(Debug, Clone)]
    enum Message {
        Step,
        Opened,
    }

    fn open(state: &mut Windows) -> Task<Message> {
        let settings = window::Settings { transparent: true, ..Default::default() };
        let (id, task) = window::open(settings);
        state.open.push(id);
        task.map(|_| Message::Opened)
    }

    fn view(state: &Windows, id: window::Id) -> Element<'_, Message> {
        match &state.video {
            Some(content) if state.open.last() == Some(&id) => video(content).into(),
            _ => container(space()).style(|_| container::background(GREEN)).into(),
        }
    }

    iced::daemon(
        || {
            let mut state = Windows { video: Some(load()), ..Default::default() };
            let task = open(&mut state);
            (state, task)
        },
        |state: &mut Windows, message| {
            let Message::Step = message else { return Task::none() };
            state.step += 1;
            match state.step {
                21.. => iced::exit(),
                20 => {
                    // The last window goes before the video does.
                    Task::batch(state.open.drain(..).map(window::close))
                }
                step if step % 4 == 0 => {
                    let old = state.open.remove(0);
                    window::close::<Message>(old).chain(open(state))
                }
                step if step % 4 == 2 => {
                    let old = state.open.remove(0);
                    open(state).chain(window::close(old))
                }
                _ => Task::none(),
            }
        },
        view,
    )
    .subscription(|_| iced::time::every(Duration::from_millis(200)).map(|_| Message::Step))
    .style(style)
    .run()
}

/// Holds up threads of GStreamer at places where that rarely happens by itself.
mod slow {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use gstreamer as gst;
    use gstreamer::glib;
    use gstreamer::prelude::*;
    use gstreamer::subclass::prelude::*;

    static AT_END: AtomicBool = AtomicBool::new(false);
    static PICTURE_ENDED: AtomicBool = AtomicBool::new(false);
    static SEEKS: AtomicBool = AtomicBool::new(false);

    /// Whether all sinks are at the end since the last time, but the pipeline doesn't know it yet.
    pub fn at_end() -> bool {
        AT_END.swap(false, Ordering::SeqCst)
    }

    /// Starts this for one of the tests, until the app ends.
    pub fn down(test: &str) {
        gst::init().unwrap();
        let tracer: Slow = glib::Object::new();
        tracer.imp().register_hook(match test {
            "slow_start" => TracerHook::ElementChangeStatePost,
            "replay" => TracerHook::ElementPostMessagePre,
            _ => panic!("nothing is slow in {test}"),
        });
        std::mem::forget(tracer);
    }

    glib::wrapper! {
        pub struct Slow(ObjectSubclass<Tracer>) @extends gst::Tracer, gst::Object;
    }

    #[derive(Default)]
    pub struct Tracer;

    #[glib::object_subclass]
    impl ObjectSubclass for Tracer {
        const NAME: &'static str = "CuriosaTestSlow";
        type Type = Slow;
        type ParentType = gst::Tracer;
    }

    impl ObjectImpl for Tracer {}
    impl GstObjectImpl for Tracer {}

    impl TracerImpl for Tracer {
        /// The source already reads the file, but what follows it isn't ready yet.
        fn element_change_state_post(
            &self,
            _: u64,
            element: &gst::Element,
            change: gst::StateChange,
            _: Result<gst::StateChangeSuccess, gst::StateChangeError>,
        ) {
            if change == gst::StateChange::ReadyToPaused && is(element, "urisourcebin") {
                std::thread::sleep(Duration::from_millis(300));
            }
        }

        /// The message that everything has ended is on its way to the pipeline.
        fn element_post_message_pre(&self, _: u64, element: &gst::Element, message: &gst::Message) {
            use gst::MessageType::{AsyncStart, Eos};
            let what = message.type_();
            // Other messages can come from elements that don't have a name yet.
            if what != Eos && what != AsyncStart {
                return;
            }
            match (element.name().as_str(), what) {
                // A seek stops the picture before the sound. So the picture has to be at its end first,
                // and the sound tells that everything is.
                ("vbin", Eos) => PICTURE_ENDED.store(true, Ordering::SeqCst),
                ("abin", Eos) => wait_for(&PICTURE_ENDED),
                // Until the seek has stopped the picture.
                ("playsink", Eos) => {
                    SEEKS.store(false, Ordering::SeqCst);
                    AT_END.store(true, Ordering::SeqCst);
                    wait_for(&SEEKS);
                }
                ("playsink", AsyncStart) => SEEKS.store(true, Ordering::SeqCst),
                _ => {}
            }
        }
    }

    /// Waits until another thread has set this, and a little longer, so that it could go on.
    fn wait_for(flag: &AtomicBool) {
        let start = Instant::now();
        while !flag.swap(false, Ordering::SeqCst) && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    fn is(element: &gst::Element, factory: &str) -> bool {
        element.factory().is_some_and(|found| found.name() == factory)
    }
}

/// A source that never stops, like GStreamer when it deadlocks.
mod stuck {
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    use gstreamer as gst;
    use gstreamer::glib;
    use gstreamer::prelude::*;
    use gstreamer::subclass::prelude::*;

    static STARTED: AtomicBool = AtomicBool::new(false);

    pub fn started() -> bool {
        STARTED.load(Ordering::Relaxed)
    }

    pub fn register() {
        gst::Element::register(None, "stucksrc", gst::Rank::PRIMARY, Stuck::static_type()).unwrap();
    }

    glib::wrapper! {
        pub struct Stuck(ObjectSubclass<Source>)
            @extends gst::Element, gst::Object, @implements gst::URIHandler;
    }

    #[derive(Default)]
    pub struct Source;

    #[glib::object_subclass]
    impl ObjectSubclass for Source {
        const NAME: &'static str = "CuriosaTestStuck";
        type Type = Stuck;
        type ParentType = gst::Element;
        type Interfaces = (gst::URIHandler,);
    }

    impl ObjectImpl for Source {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_element_flags(gst::ElementFlags::SOURCE);
            let pad = gst::Pad::builder(gst::PadDirection::Src).name("src").build();
            self.obj().add_pad(&pad).unwrap();
        }
    }

    impl GstObjectImpl for Source {}

    impl ElementImpl for Source {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                gst::subclass::ElementMetadata::new("Stuck", "Source", "Never stops", "Curiosa")
            });
            Some(&METADATA)
        }

        fn change_state(
            &self,
            change: gst::StateChange,
        ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
            match change {
                gst::StateChange::ReadyToPaused => STARTED.store(true, Ordering::Relaxed),
                gst::StateChange::PausedToReady => loop {
                    std::thread::park();
                },
                _ => {}
            }
            self.parent_change_state(change)
        }
    }

    impl URIHandlerImpl for Source {
        const URI_TYPE: gst::URIType = gst::URIType::Src;

        fn protocols() -> &'static [&'static str] {
            &["stuck"]
        }

        fn uri(&self) -> Option<String> {
            Some("stuck://video".into())
        }

        fn set_uri(&self, _: &str) -> Result<(), glib::Error> {
            Ok(())
        }
    }
}
