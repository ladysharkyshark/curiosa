//! Sites that don't exist, with videos that are only colours.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::{
    Account, Block, ChoiceSetting, Comment, CommentPage, Creator, CreatorItem, CreatorPage, Error,
    Features, FollowTarget, Header, HomeSection, Info, Link, Media, Niche, NichePage,
    NumberSetting, Protocol, Quality, Query, RequestError, Setting, SettingKind, SettingOption,
    Short, ShortPage, ShortsSource, Stream, Video, VideoItem, VideoPage, Watched,
};
use curiosa_core::{
    Answer, CallError, Cookies, Core, Fetch, Library, Request, Response, SettingValue,
    SettingValues, Setup, Site,
};
use gstreamer as gst;
use gstreamer::prelude::*;

const PAGE: usize = 24;
const PAGES: usize = 3;

#[derive(Clone)]
pub struct Fake {
    info: Info,
    folder: PathBuf,
    /// From the settings.
    server: Option<String>,
}

impl Fake {
    /// The videos are in this folder.
    pub fn new(id: &str, name: &str, folder: &Path) -> Self {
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
                | Features::MIN_HEIGHT
                | Features::ACCOUNT
                | Features::FAVOURITES
                | Features::SUBSCRIPTIONS
                | Features::SHORTS
                | Features::NICHES,
            sorts: vec![],
            filters: vec![],
        };
        Self { info, folder: folder.into(), server: None }
    }

    /// A site that needs a server and a token, and has something of everything to set.
    pub fn with_settings(folder: &Path) -> Self {
        let mut site = Self::new("gamma", "Gamma", folder);
        let setting = |id: &str, name: &str, description: &str, kind| Setting {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            kind,
        };
        let option = |id: &str, name: &str| SettingOption { id: id.into(), name: name.into() };
        let number = NumberSetting { default: 24, min: 10, max: 100 };
        let order = ChoiceSetting {
            default: "new".into(),
            options: vec![option("new", "Newest first"), option("old", "Oldest first")],
        };
        site.info.site_hosts.clear();
        site.info.token_page = Some("/tokens".into());
        site.info.features |= Features::NEEDS_ACCOUNT
            | Features::REPORT_WATCHED
            | Features::SET_LIKED
            | Features::SET_SUBSCRIBED;
        site.info.settings = vec![
            setting(
                "server",
                "Server",
                "Where your library runs, such as https://library.example.com:8443",
                SettingKind::Server,
            ),
            setting(
                "hide",
                "Hide watched videos",
                "Lists leave out what you watched already",
                SettingKind::Toggle(false),
            ),
            setting("count", "Videos per page", "", SettingKind::Number(number)),
            setting("order", "Order", "", SettingKind::Choice(order)),
        ];
        site
    }
}

/// The app as it is in the test, with the two sites, and plugins from repos that are files in `net`.
pub async fn core(folder: &Path) -> Core {
    let library = Library::open(&folder.join("library.db")).unwrap();
    let site = |id, name| Arc::new(Fake::new(id, name, folder)) as Arc<dyn Site>;
    let setup = Setup {
        installed: Some(folder.join("plugins-from-repos")),
        fetch: Some(Arc::new(Net(folder.join("net")))),
        sites: vec![
            site("alpha", "Alpha"),
            site("beta", "Beta"),
            Arc::new(Fake::with_settings(folder)),
        ],
        ..Setup::default()
    };
    Core::load(setup, library).await.unwrap()
}

/// Answers with files, because the test changes them while the app runs in another process.
struct Net(PathBuf);

/// The file for an address.
pub fn net_file(url: &str) -> String {
    url.replace('/', "_")
}

impl Fetch for Net {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        let file = std::fs::read(self.0.join(net_file(request.url.as_str())));
        Box::pin(async {
            // Long enough to see that something goes on.
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok(match file {
                Ok(body) => Response { status: 200, body: body.into(), ..Response::default() },
                Err(_) => Response { status: 404, ..Response::default() },
            })
        })
    }
}

/// Has a line for every list that a site was asked for.
const ASKED: &str = "asked";

/// How often the sites were asked for the first page of a list.
pub fn asked(folder: &Path, words: &str) -> usize {
    let asked = std::fs::read_to_string(folder.join(ASKED)).unwrap_or_default();
    asked.lines().filter(|line| *line == words).count()
}

/// Has a line for everything that someone let a site know.
const TOLD: &str = "told";

pub fn told(folder: &Path) -> String {
    std::fs::read_to_string(folder.join(TOLD)).unwrap_or_default()
}

fn add_line(file: &Path, line: &str) {
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(file).unwrap();
    writeln!(file, "{line}").unwrap();
}

/// With this file in its folder, no site has details of videos.
pub const OFFLINE: &str = "offline";

/// Makes a green video of 60 seconds and a white one of 2, with a quiet tone.
pub fn make_video(folder: &Path) {
    gst::init().unwrap();
    let vp8 = "vp8enc deadline=1 keyframe-max-dist=30";
    let green = ("green", 60);
    make(folder, green, vp8, "webmmux", "green.webm");
    make(folder, ("white", 2), vp8, "webmmux", "preview.webm");
    std::fs::copy(folder.join("green.webm"), folder.join("adaptive.webm")).unwrap();
    // For downloads, which have to be MP4.
    make(
        folder,
        green,
        "vp9enc deadline=1 cpu-used=8 keyframe-max-dist=30 ! vp9parse",
        "mp4mux",
        "green.mp4",
    );
}

fn make(folder: &Path, (pattern, seconds): (&str, u32), encoder: &str, mux: &str, file: &str) {
    let queue = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=0";
    let pipeline = format!(
        "videotestsrc pattern={pattern} num-buffers={} ! video/x-raw,format=I420,width=320,height=180,\
         framerate=30/1 ! {encoder} ! {queue} ! {mux} name=mux ! \
         filesink location={}/{file} \
         audiotestsrc volume=0.01 num-buffers={} samplesperbuffer=960 ! audio/x-raw,rate=48000 ! \
         opusenc ! {queue} ! mux. ",
        seconds * 30,
        folder.display(),
        seconds * 50,
    );
    let pipeline = gst::parse::launch(&pipeline).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let kinds = [gst::MessageType::Eos, gst::MessageType::Error];
    let message =
        pipeline.bus().unwrap().timed_pop_filtered(gst::ClockTime::from_seconds(60), &kinds);
    pipeline.set_state(gst::State::Null).unwrap();
    assert_eq!(message.expect("it takes too long").type_(), gst::MessageType::Eos);
}

/// The folder with the videos, in the app's process.
pub const FOLDER: &str = "CURIOSA_TEST_FOLDER";

fn item(site: &str, words: &str, number: usize) -> VideoItem {
    let folder = PathBuf::from(std::env::var_os(FOLDER).unwrap());
    VideoItem {
        id: format!("{words}-{number}"),
        title: format!("Video {number} for {words}, with a title that needs two lines on a card"),
        thumbnail: (number % 10 != 9).then(|| format!("https://{site}.test/{number}.png")),
        // Alpha has clips, and Beta has animated pictures.
        preview: (site == "alpha").then(|| format!("file://{}/preview.webm", folder.display())),
        animation: (site == "beta").then(|| "https://beta.test/colours.webp".into()),
        // Alpha has a mark for one of them.
        watched: (site == "alpha" && number == 1)
            .then_some(Watched { position: None, finished: true }),
        duration: Some(20 + number as u32 * 97),
        height: Some(if number.is_multiple_of(3) { 2160 } else { 1080 }),
        views: Some(1234 * number as u64),
        rating: Some(90),
        uploaded: None,
        creator: Some(CreatorItem {
            id: "somebody".into(),
            name: "Somebody".into(),
            avatar: None,
            ai: false,
        }),
        // The site says so at every second one of these.
        ai: words == "robots" && number.is_multiple_of(2),
    }
}

const NICHES: [&str; 5] =
    ["Lighthouses", "Tide pools", "Slow trains", "Night markets", "Paper birds"];

fn niche(name: &str) -> Niche {
    Niche {
        id: name.to_lowercase(),
        name: name.into(),
        description: None,
        picture: Some(format!("https://alpha.test/{}.png", name.len())),
        members: Some(name.len() as u64 * 1234),
        videos: Some(name.len() as u64 * 56),
    }
}

/// Answers after a while, as a site does. The second site is slower.
fn after<T: Send + 'static, E: Send + 'static>(
    site: &str,
    result: Result<T, E>,
) -> Answer<'static, T, E> {
    let wait = Duration::from_millis(if site == "alpha" { 100 } else { 400 });
    Box::pin(async move {
        tokio::time::sleep(wait).await;
        result
    })
}

impl Fake {
    fn page(&self, words: &str, cursor: Option<String>) -> Answer<'static, VideoPage> {
        let site = &self.info.id;
        if words == "blocked" && site == "beta" {
            return after(site, Err(CallError::Site(Error::Blocked(Block::AgeCheck))));
        }
        if cursor.is_none() {
            add_line(&self.folder.join(ASKED), words);
        }
        let page: usize = cursor.map_or(0, |cursor| cursor.parse().unwrap());
        let items = page * PAGE..(page + 1) * PAGE;
        let items = items.map(|number| item(site, words, number)).collect();
        let next = (page + 1 < PAGES).then(|| (page + 1).to_string());
        after(site, Ok(VideoPage { items, next }))
    }
}

impl Site for Fake {
    fn info(&self) -> &Info {
        &self.info
    }

    fn home(&self, section: HomeSection, cursor: Option<String>) -> Answer<'_, VideoPage> {
        match section {
            HomeSection::Recommended if self.info.id == "beta" => {
                after("beta", Err(CallError::Site(Error::LoginRequired)))
            }
            HomeSection::Recommended => self.page("home", cursor),
            HomeSection::Popular => self.page("popular", cursor),
            HomeSection::Newest => self.page("newest", cursor),
        }
    }

    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page(&query.text, cursor)
    }

    fn niches(&self, words: Option<String>, cursor: Option<String>) -> Answer<'_, NichePage> {
        assert_eq!(cursor, None);
        let words = words.unwrap_or_default();
        add_line(&self.folder.join(ASKED), &format!("niches {words}"));
        let items = NICHES.iter().filter(|name| name.to_lowercase().contains(words.as_str()));
        let items = items.map(|name| niche(name)).collect();
        after(&self.info.id, Ok(NichePage { items, next: None }))
    }

    fn niche(&self, id: String) -> Answer<'_, Niche> {
        let name = NICHES.iter().find(|name| name.to_lowercase() == id);
        let result = name.map(|name| Niche {
            description: Some(format!("Everything about {id}.")),
            ..niche(name)
        });
        after(&self.info.id, result.ok_or(CallError::Site(Error::NotFound)))
    }

    fn shorts(&self, source: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        let words = match source {
            ShortsSource::Niche(id) => id,
            _ => "short".into(),
        };
        // Without it, there would be two of each number, and which one comes first is by chance.
        if self.info.id != "alpha" {
            return after("alpha", Ok(ShortPage { items: vec![], next: None }));
        }
        let page = self.page(&words, cursor);
        Box::pin(async move {
            let page = page.await?;
            let items = page.items.into_iter().map(|item| Short {
                url: format!("https://alpha.test/video/{}", item.id),
                liked: None,
                view_ticket: None,
                // Only the first one is in the list with everything.
                media: item.id.ends_with("-0").then(|| Media {
                    streams: vec![Stream {
                        url: item.preview.clone().unwrap(),
                        protocol: Protocol::File,
                        quality: Quality::Height(180),
                        codec: None,
                        headers: vec![],
                    }],
                    subtitles: vec![],
                    intro: None,
                }),
                niches: NICHES[..2].iter().map(|name| niche(name)).collect(),
                item,
            });
            Ok(ShortPage {
                items: items.filter(|s| s.item.id != "short-1").collect(),
                next: page.next,
            })
        })
    }

    fn creator_videos(&self, id: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        assert!(["someone", "somebody"].contains(&id.as_str()));
        self.page("creator", cursor)
    }

    fn creator(&self, id: String) -> Answer<'_, Creator> {
        let site = &self.info.id;
        let creator = Creator {
            item: CreatorItem {
                id: id.clone(),
                name: if id == "someone" { "Someone" } else { "Somebody" }.into(),
                avatar: Some(format!("https://{site}.test/7.png")),
                ai: false,
            },
            url: format!("https://{site}.test/creator/{id}"),
            description: Some("What they say about themselves.".into()),
            videos: Some(72),
            subscribers: Some(212_345),
        };
        after(site, Ok(creator))
    }

    fn logged_in(&self, _: Cookies) -> Option<Arc<dyn Site>> {
        Some(Arc::new(self.clone()))
    }

    fn with_settings(&self, values: &SettingValues) -> Option<Arc<dyn Site>> {
        let server = values.get("server").and_then(|value| match value {
            SettingValue::Server(address) => Some(address.clone()),
            _ => None,
        });
        Some(Arc::new(Self { server, ..self.clone() }))
    }

    fn server(&self) -> Option<&str> {
        self.server.as_deref()
    }

    fn account(&self) -> Answer<'_, Account> {
        after(&self.info.id, Ok(Account { name: "reader".into(), premium: true }))
    }

    fn favourites(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page("favourites", cursor)
    }

    fn subscriptions(&self, _: Option<String>) -> Answer<'_, CreatorPage> {
        let item = |id: &str, name: &str| CreatorItem {
            id: id.into(),
            name: name.into(),
            avatar: None,
            ai: false,
        };
        let items = vec![item("someone", "Someone"), item("somebody", "Somebody")];
        after(&self.info.id, Ok(CreatorPage { items, next: None, missing: vec![] }))
    }

    fn report_watched(&self, video: String, position: u32, _: Option<u32>) -> Answer<'_, ()> {
        add_line(&self.folder.join(TOLD), &format!("watched {video} to {position}"));
        after(&self.info.id, Ok(()))
    }

    fn set_liked(&self, video: String, liked: bool) -> Answer<'_, ()> {
        add_line(&self.folder.join(TOLD), &format!("likes {video}: {liked}"));
        after(&self.info.id, Ok(()))
    }

    fn set_subscribed(&self, target: FollowTarget, subscribed: bool) -> Answer<'_, ()> {
        add_line(&self.folder.join(TOLD), &format!("follows {target:?}: {subscribed}"));
        after(&self.info.id, Ok(()))
    }

    fn comments(&self, _: String, cursor: Option<String>) -> Answer<'_, CommentPage> {
        let page = cursor.as_deref().unwrap_or("first");
        let comment = |id: &str, parent: Option<&str>| Comment {
            id: format!("{page} {id}"),
            parent: parent.map(|parent| format!("{page} {parent}")),
            author: format!("reader_{id}"),
            text: "What they thought of it, which sometimes takes more than one line.".into(),
            posted: Some(1_700_000_000),
            likes: Some(12),
        };
        let items = vec![comment("1", None), comment("1.1", Some("1")), comment("2", None)];
        let next = cursor.is_none().then(|| "second".into());
        after(&self.info.id, Ok(CommentPage { items, next }))
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        let site = &self.info.id;
        let number = id.rsplit('-').next().unwrap().parse().unwrap();
        let stream = |file: &str, quality| Stream {
            url: format!("file://{}/{file}", self.folder.display()),
            protocol: Protocol::File,
            quality,
            codec: None,
            headers: vec![],
        };
        // The first one does not work, so the app has to try the next one.
        let streams = vec![
            stream("missing.webm", Quality::Height(1080)),
            stream("adaptive.webm", Quality::Adaptive),
            stream("green.webm", Quality::Height(720)),
        ];
        if self.folder.join(OFFLINE).exists() {
            let error = RequestError::Network("there is no network".into());
            return after(site, Err(CallError::Site(Error::Request(error))));
        }
        let video = Video {
            item: item(site, if id.starts_with("ai-") { "robots" } else { "details" }, number),
            url: format!("https://{site}.test/video/{id}"),
            description: Some("What the uploader wrote.".into()),
            view_ticket: None,
            liked: self.info.features.contains(Features::SET_LIKED).then_some(false),
            performers: vec![CreatorItem {
                id: "someone".into(),
                name: "Someone".into(),
                avatar: None,
                ai: false,
            }],
            tags: (0..30).map(|number| format!("tag {number}")).collect(),
            related: (100..108).map(|number| item(site, "related", number)).collect(),
            niches: if id.starts_with("short") {
                NICHES[..2].iter().map(|name| niche(name)).collect()
            } else {
                vec![]
            },
            media: match number {
                1 => Err(Error::PremiumRequired),
                _ => Ok(Media { streams, subtitles: vec![], intro: None }),
            },
        };
        after(site, Ok(video))
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        let site = &self.info.id;
        if url.ends_with(".webp") {
            return after(site, Ok(include_bytes!("../colours.webp").to_vec()));
        }
        let number: u32 = url.trim_end_matches(".png").rsplit('/').next().unwrap().parse().unwrap();
        // Alpha is blue and Beta is red.
        let shade = (number * 37 % 100) as u8;
        let colour = if site == "alpha" { [shade, shade, 255] } else { [255, shade, shade] };
        let picture = image::RgbImage::from_pixel(640, 360, image::Rgb(colour));
        let mut bytes = Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        after(site, Ok(bytes.into_inner()))
    }

    /// Slow, and the connection breaks off in the middle.
    fn open<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [Header],
    ) -> Answer<'a, (String, Response), RequestError> {
        Box::pin(async move {
            if url.ends_with("adaptive.webm") {
                // Downloads take the other one, which has a known height.
                let body = b"#EXTM3U\n#EXTINF:1,\n0.ts\n".to_vec().into();
                return Ok((url.into(), Response { status: 200, body, ..Response::default() }));
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            if !url.ends_with("green.webm") {
                return Ok((url.into(), Response { status: 404, ..Response::default() }));
            }
            let all = std::fs::read(self.folder.join("green.mp4")).unwrap();
            let named = |name: &str, value| Header { name: name.into(), value };
            let range = headers.iter().find(|header| header.name.eq_ignore_ascii_case("range"));
            let (status, headers, body) = match range {
                Some(range) => {
                    let start = range.value.strip_prefix("bytes=").unwrap();
                    let start: usize = start.trim_end_matches('-').parse().unwrap();
                    let range = format!("bytes {start}-{}/{}", all.len() - 1, all.len());
                    (206, named("Content-Range", range), &all[start..])
                }
                None => {
                    (200, named("Content-Length", all.len().to_string()), &all[..all.len() / 2])
                }
            };
            let response = Response {
                status,
                headers: vec![headers],
                body: body.to_vec().into(),
                ..Response::default()
            };
            Ok((url.into(), response))
        })
    }

    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        let start = format!("https://{}.test/video/", self.info.id);
        let id = url.strip_prefix(&start).map(|id| Link::Video(id.into()));
        Box::pin(async { Ok(id) })
    }
}
