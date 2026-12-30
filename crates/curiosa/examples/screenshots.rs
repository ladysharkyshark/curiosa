//! Takes the pictures of the app for the README, in niri without a screen, with sites that don't exist.
//!
//! `cargo run -p curiosa --example screenshots` writes them to `docs/screenshots`.

#[allow(dead_code, reason = "this needs only a part of it")]
#[path = "../../curiosa-video/tests/headless/weston.rs"]
mod weston;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::{
    Comment, CommentPage, Creator, CreatorItem, Error, Features, HomeSection, Info, Media,
    Protocol, Quality, Query, RequestError, Stream, Video, VideoItem, VideoPage,
};
use curiosa_core::{Answer, Core, Library, Site, SiteVideo};
use curiosa_made_up::{COMMENTS, LARGE, VIDEOS};
use gstreamer as gst;
use gstreamer::prelude::*;
use weston::Weston;

/// In pixels. The window has half of that in each direction, for people with sharp screens.
const SIZE: (u32, u32) = (2560, 1600);
/// The folder with the videos, in the app's process.
const FOLDER: &str = "CURIOSA_SCREENSHOTS_FOLDER";
/// Of the only video that is played, in seconds.
const LENGTH: u32 = 14 * 60 + 32;

fn main() {
    if let Some(folder) = std::env::var_os(FOLDER) {
        curiosa::run(core(Path::new(&folder)), "").unwrap();
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    make_video(folder.path());
    remember_something(folder.path());

    let mut app = App::start(folder.path());
    app.wait(4);
    // "Popular".
    app.click(461, 94);
    app.point(1270, 790);
    app.wait(3);
    app.save("home");

    app.click(350, 200);
    app.wait(4);
    app.point(640, 300);
    app.wait(1);
    app.save("video");

    app.run("wtype", &["-k", "Escape"]);
    app.wait(1);
    app.run("wtype", &["/"]);
    app.wait(1);
    app.run("wtype", &["greenhouse", "-k", "Return"]);
    app.point(1000, 790);
    app.wait(3);
    app.save("search");
}

/// The app, and the screen that nobody sees.
struct App {
    weston: Weston,
    process: Child,
}

impl App {
    fn start(folder: &Path) -> Self {
        let config = "output \"winit\" { scale 2; }
             layout { gaps 0; focus-ring { off; }; default-column-width { proportion 1.0; }; }
             gestures { hot-corners { off; }; }
             cursor { hide-after-inactive-ms 1; }
             prefer-no-csd";
        let weston = Weston::with_niri_config(SIZE, config);
        let process = Command::new(std::env::current_exe().unwrap())
            .env(FOLDER, folder)
            .env("WAYLAND_DISPLAY", weston.socket())
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            // The same as in the tests.
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("VK_LOADER_DRIVERS_SELECT", "*lvp*")
            .env("LIBVA_DRIVER_NAME", "none")
            .env("HOME", folder)
            .env_remove("XDG_CONFIG_HOME")
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        Self { weston, process }
    }

    fn wait(&mut self, seconds: u64) {
        std::thread::sleep(Duration::from_secs(seconds));
        assert!(self.process.try_wait().unwrap().is_none(), "the app stopped");
    }

    fn run(&self, program: &str, arguments: &[&str]) {
        let mut command = Command::new(program);
        let status = command.args(arguments).env("WAYLAND_DISPLAY", self.weston.socket()).status();
        assert!(status.unwrap().success(), "{program} {arguments:?}");
    }

    /// Moves the mouse to a place in logical pixels.
    fn point(&self, x: i32, y: i32) {
        self.run("wlrctl", &["pointer", "move", "-9999", "-9999"]);
        self.run("wlrctl", &["pointer", "move", &x.to_string(), &y.to_string()]);
    }

    fn click(&self, x: i32, y: i32) {
        self.point(x, y);
        self.run("wlrctl", &["pointer", "click", "left"]);
    }

    fn save(&self, name: &str) {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
        std::fs::create_dir_all(&folder).unwrap();
        let file = std::fs::File::create(folder.join(format!("{name}.jpg"))).unwrap();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 88);
        self.weston.screenshot().write_with_encoder(encoder).unwrap();
        println!("{name}");
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Makes a video that shows the same picture all the time.
fn make_video(folder: &Path) {
    gst::init().unwrap();
    std::fs::write(folder.join("picture.jpg"), LARGE).unwrap();
    let pipeline = format!(
        "filesrc location={0}/picture.jpg ! jpegdec ! videoconvert ! imagefreeze num-buffers={LENGTH} ! \
         video/x-raw,format=I420,framerate=1/1 ! \
         vp8enc deadline=1 cpu-used=8 threads=4 target-bitrate=8000000 min-quantizer=2 max-quantizer=20 ! \
         webmmux ! filesink location={0}/video.webm",
        folder.display(),
    );
    let pipeline = gst::parse::launch(&pipeline).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let kinds = [gst::MessageType::Eos, gst::MessageType::Error];
    let bus = pipeline.bus().unwrap();
    let message = bus.timed_pop_filtered(gst::ClockTime::from_seconds(300), &kinds);
    pipeline.set_state(gst::State::Null).unwrap();
    let message = message.expect("it takes too long");
    assert_eq!(message.type_(), gst::MessageType::Eos, "{message:?}");
}

fn core(folder: &Path) -> Core {
    let library = Library::open(&folder.join("library.db")).unwrap();
    library.change_settings(|settings| settings.set_wants_welcome(false)).unwrap();
    let site = |id, name, first| Arc::new(MadeUp::new(id, name, first, folder)) as Arc<dyn Site>;
    let sites = vec![site("hothouse", "Hothouse", 0), site("orangery", "Orangery", 12)];
    Core::with_sites(sites, library)
}

/// As if someone had used the app for a while.
fn remember_something(folder: &Path) {
    let core = core(folder);
    let library = core.library();
    let video = |site: &str, number| SiteVideo { site: site.into(), item: item(number) };
    for (site, number) in [("orangery", 14), ("hothouse", 3), ("hothouse", 7)] {
        let video = video(site, number);
        let length = Duration::from_secs(video.item.duration.unwrap().into());
        library.open_video(&video).unwrap();
        library.watched_to(site, &video.item.id, length, Some(length)).unwrap();
    }
    for (name, numbers) in [("Rainy Sundays", 2..9), ("Slippers only", 14..18)] {
        let playlist = library.create_playlist(name).unwrap();
        for number in numbers {
            let site = if number < 12 { "hothouse" } else { "orangery" };
            library.add_to_playlist(playlist, &video(site, number)).unwrap();
        }
    }
}

/// A site that has some of the flowers.
struct MadeUp {
    info: Info,
    /// Of its videos.
    first: usize,
    folder: PathBuf,
}

/// How many videos each site has.
const PAGE: usize = 12;

impl MadeUp {
    fn new(id: &str, name: &str, first: usize, folder: &Path) -> Self {
        let info = Info {
            id: id.into(),
            name: name.into(),
            version: 1,
            site_hosts: vec![format!("{id}.test")],
            media_hosts: vec![],
            login_values: vec![],
            login_addresses: vec![],
            token_page: None,
            settings: vec![],
            features: Features::RECOMMENDED
                | Features::POPULAR
                | Features::NEWEST
                | Features::SEARCH
                | Features::CREATORS
                | Features::COMMENTS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER
                | Features::MIN_HEIGHT,
            sorts: vec![],
            filters: vec![],
        };
        Self { info, first, folder: folder.into() }
    }

    fn page(&self) -> VideoPage {
        VideoPage { items: (self.first..self.first + PAGE).map(item).collect(), next: None }
    }

    fn media(&self) -> Media {
        let stream = Stream {
            url: format!("file://{}/video.webm", self.folder.display()),
            protocol: Protocol::File,
            quality: Quality::Height(1080),
            codec: None,
            headers: vec![],
        };
        Media { streams: vec![stream], subtitles: vec![], intro: None }
    }
}

fn creator(name: &str) -> CreatorItem {
    let number = VIDEOS.iter().position(|video| video.creator == name).unwrap();
    CreatorItem { id: name.into(), name: name.into(), avatar: Some(number.to_string()), ai: false }
}

fn item(number: usize) -> VideoItem {
    let video = VIDEOS[number];
    let shuffled = number as u32 * 7919 % 1801;
    VideoItem {
        id: number.to_string(),
        title: video.title.into(),
        thumbnail: Some(number.to_string()),
        preview: None,
        animation: None,
        watched: None,
        duration: Some(if number == 0 { LENGTH } else { 312 + shuffled }),
        height: Some(if number.is_multiple_of(3) { 2160 } else { 1080 }),
        views: Some(48_213 + u64::from(shuffled) * 977),
        rating: Some(97 - (shuffled % 9) as u8),
        uploaded: None,
        creator: Some(creator(video.creator)),
        ai: false,
    }
}

/// All pages of this site are there at once.
fn answer<T: Send + 'static, E: Send + 'static>(answer: T) -> Answer<'static, T, E> {
    Box::pin(async { Ok(answer) })
}

impl Site for MadeUp {
    fn info(&self) -> &Info {
        &self.info
    }

    fn home(&self, _: HomeSection, _: Option<String>) -> Answer<'_, VideoPage> {
        answer(self.page())
    }

    fn search(&self, _: Query, _: Option<String>) -> Answer<'_, VideoPage> {
        let mut page = self.page();
        // So that it doesn't look like the start page.
        page.items.rotate_left(5);
        answer(page)
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        let Ok(number) = id.parse() else {
            return Box::pin(async { Err(Error::NotFound.into()) });
        };
        let item = item(number);
        answer(Video {
            url: format!("https://{}.test/video/{id}", self.info.id),
            description: Some(
                "One window, one vase, and nowhere to be. Filmed in a single morning.".into(),
            ),
            view_ticket: None,
            liked: None,
            performers: ["Violet Hours", "Rose Madder"].map(creator).into(),
            tags: ["pink", "window light", "slow", "greenhouse", "close-up", "stems", "no pots"]
                .map(Into::into)
                .into(),
            related: self.page().items.into_iter().filter(|other| other.id != item.id).collect(),
            niches: vec![],
            media: Ok(self.media()),
            item,
        })
    }

    fn creator(&self, id: String) -> Answer<'_, Creator> {
        answer(Creator {
            url: format!("https://{}.test/creator/{id}", self.info.id),
            item: creator(&id),
            description: Some("Growing slowly, and in all directions.".into()),
            videos: Some(PAGE as u32),
            subscribers: Some(212_345),
        })
    }

    fn creator_videos(&self, _: String, _: Option<String>) -> Answer<'_, VideoPage> {
        answer(self.page())
    }

    fn comments(&self, _: String, _: Option<String>) -> Answer<'_, CommentPage> {
        let mut items: Vec<Comment> = vec![];
        for (number, (author, text)) in COMMENTS.into_iter().enumerate() {
            let reply = text.strip_prefix("> ");
            let parent = reply.and(items.last()).map(|comment| comment.id.clone());
            items.push(Comment {
                id: number.to_string(),
                parent,
                author: author.into(),
                text: reply.unwrap_or(text).into(),
                posted: None,
                likes: Some(212 / (number as i32 + 1)),
            });
        }
        answer(CommentPage { items, next: None })
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        let picture = VIDEOS[url.parse::<usize>().unwrap()].picture;
        answer(picture.to_vec())
    }
}
