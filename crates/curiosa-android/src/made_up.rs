//! Sites that don't exist, for tests and screenshots. Their videos are in the assets of the app, see
//! `android/videos.sh`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use curiosa_core::types::{
    Account, Block, ChoiceSetting, Comment, CommentPage, Creator, CreatorItem, CreatorPage, Error,
    Features, FollowTarget, Header, HomeSection, Info, Intro, Link, Media, Niche, NichePage,
    NumberSetting, Protocol, Quality, Query, RequestError, Setting, SettingKind, SettingOption,
    Short, ShortPage, ShortsSource, Sort, Stream, Video, VideoItem, VideoPage,
};
use curiosa_core::{Answer, CallError, Cookies, Response, SettingValue, SettingValues, Site};
use curiosa_made_up::{COMMENTS, NICHES, SHORTS, VIDEOS};
use url::Url;

const PAGE: usize = 12;
const PAGES: usize = 3;
/// Seconds. The videos are as long.
const LENGTH: u32 = 20;
const SHORT_LENGTH: u32 = 5;
/// The page of a creator says so too.
const UPLOADED: u32 = (PAGE * PAGES) as u32;

static STOPPED: AtomicUsize = AtomicUsize::new(0);

/// How many calls were dropped before they had an answer.
#[cfg(test)]
pub fn stopped() -> usize {
    STOPPED.load(Ordering::SeqCst)
}

/// Two sites that differ in how fast they are, and one that runs on someone's own server.
pub fn sites() -> Vec<Arc<dyn Site>> {
    [("alpha", "Alpha"), ("beta", "Beta"), ("gamma", "Gamma")]
        .map(|(id, name)| Arc::new(MadeUp::new(id, name)) as _)
        .into()
}

#[derive(Clone)]
struct MadeUp {
    info: Info,
    /// Only Gamma has one.
    server: Option<String>,
    login: Option<Cookies>,
    /// How often someone asked for the videos of Bea.
    asked: Arc<AtomicUsize>,
}

/// What Gamma can be set to.
fn settings() -> Vec<Setting> {
    let option = |id: &str, name: &str| SettingOption { id: id.into(), name: name.into() };
    let order = ChoiceSetting {
        default: "new".into(),
        options: vec![option("new", "Newest"), option("old", "Oldest")],
    };
    let number = NumberSetting { default: 24, min: 10, max: 100 };
    let setting = |id: &str, name: &str, description: &str, kind| Setting {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        kind,
    };
    vec![
        setting("server", "Server", "Where your Gamma is.", SettingKind::Server),
        setting("loud", "Loud", "", SettingKind::Toggle(false)),
        setting("per-page", "Videos on a page", "From 10 to 100.", SettingKind::Number(number)),
        setting("order", "Order", "What comes first.", SettingKind::Choice(order)),
    ]
}

impl MadeUp {
    fn new(id: &str, name: &str) -> Self {
        let own = id == "gamma";
        let info = Info {
            id: id.into(),
            name: name.into(),
            version: 1,
            site_hosts: vec![format!("{id}.test")],
            media_hosts: vec![],
            login_values: vec![],
            login_addresses: vec![],
            token_page: own.then(|| "/tokens".into()),
            settings: if own { settings() } else { vec![] },
            features: Features::RECOMMENDED
                | Features::POPULAR
                | Features::NEWEST
                | Features::SEARCH
                | Features::CREATORS
                | Features::COMMENTS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER
                | match id {
                    "alpha" => {
                        Features::MIN_HEIGHT
                            | Features::SHORTS
                            | Features::NICHES
                            | Features::ACCOUNT
                            | Features::REPORT_WATCHED
                            | Features::SUBSCRIPTIONS
                            | Features::FAVOURITES
                            | Features::SET_LIKED
                            | Features::SET_SUBSCRIBED
                    }
                    "gamma" => Features::ACCOUNT,
                    _ => Features::SHORTS,
                },
            sorts: vec![Sort::Newest, Sort::MostViewed, Sort::TopRated, Sort::Longest],
            filters: vec![],
        };
        Self { info, server: None, login: None, asked: Arc::default() }
    }

    fn id(&self) -> &str {
        &self.info.id
    }

    /// Answers after a moment, as a site does.
    fn after<T: Send + 'static, E: Send + 'static>(
        &self,
        result: Result<T, E>,
    ) -> Answer<'static, T, E> {
        let wait = Duration::from_millis(if self.id() == "alpha" { 20 } else { 80 });
        Box::pin(async move {
            tokio::time::sleep(wait).await;
            result
        })
    }

    fn page(&self, words: &str, cursor: Option<String>) -> Answer<'static, VideoPage> {
        match (words, self.id()) {
            ("panic", "alpha") => return Box::pin(async { panic!("on purpose") }),
            ("blocked", "beta") => {
                return self.after(Err(CallError::Site(Error::Blocked(Block::AgeCheck))));
            }
            _ => {}
        }
        let page: usize = cursor.and_then(|cursor| cursor.parse().ok()).unwrap_or(0);
        let items = page * PAGE..(page + 1) * PAGE;
        let items = items.map(|number| item(self.id(), words, number)).collect();
        let next = (page + 1 < PAGES).then(|| (page + 1).to_string());
        self.after(Ok(VideoPage { items, next }))
    }
}

/// A video. `words` say where it was found.
pub fn item(site: &str, words: &str, number: usize) -> VideoItem {
    let is_short = words.starts_with("short");
    let (picture, video) = if is_short {
        let number = number % SHORTS.len();
        (format!("short-{number}"), SHORTS[number])
    } else {
        // Beta starts in the middle, so that the sites don't look the same.
        let number = (number + if site == "alpha" { 0 } else { PAGE }) % VIDEOS.len();
        (number.to_string(), VIDEOS[number])
    };
    let duration = match number {
        _ if is_short => SHORT_LENGTH,
        // The one that the tests watch, so this is true.
        0 => LENGTH,
        _ => 312 + number as u32 * 7919 % 1801,
    };
    VideoItem {
        id: format!("{}-{number}", words.replace([' ', '-'], "_")),
        title: video.title.into(),
        thumbnail: Some(format!("https://{site}.test/{picture}")),
        preview: (site == "alpha").then(|| "asset:///videos/h264-480/index.m3u8".into()),
        animation: None,
        watched: None,
        duration: Some(duration),
        height: Some(1080),
        views: Some(1234 * (number as u64 + 1)),
        rating: Some(94),
        uploaded: None,
        creator: Some(if number == 0 || is_short {
            ann(site)
        } else {
            uploader(site, video.creator)
        }),
        // The site says so at every second one of these.
        ai: words == "robots" && number.is_multiple_of(2),
    }
}

/// Everybody who isn't Ann or Bea.
fn uploader(site: &str, name: &str) -> CreatorItem {
    creator(site, &name.to_lowercase().replace(|c: char| !c.is_ascii_alphabetic(), "_"), name)
}

fn ann(site: &str) -> CreatorItem {
    let name = if site == "alpha" { "Ann of Alpha" } else { "Ann of Beta" };
    creator(site, "ann", name)
}

fn creator(site: &str, id: &str, name: &str) -> CreatorItem {
    let picture = VIDEOS.iter().position(|video| video.creator == name).unwrap_or(7);
    let avatar = Some(format!("https://{site}.test/{picture}"));
    CreatorItem { id: id.into(), name: name.into(), avatar, ai: false }
}

/// Counts when it is dropped before the end.
struct Slow;

impl Drop for Slow {
    fn drop(&mut self) {
        STOPPED.fetch_add(1, Ordering::SeqCst);
        log::info!("made-up: a call was stopped");
    }
}

fn niche(name: &str) -> Niche {
    Niche {
        id: name.to_lowercase().replace(' ', "_"),
        name: name.into(),
        description: None,
        picture: Some(format!("https://alpha.test/{}", name.len())),
        members: Some(name.len() as u64 * 1234),
        videos: Some(name.len() as u64 * 56),
    }
}

impl Site for MadeUp {
    fn info(&self) -> &Info {
        &self.info
    }

    fn with_settings(&self, values: &SettingValues) -> Option<Arc<dyn Site>> {
        let server = match values.get("server") {
            Some(SettingValue::Server(address)) => Some(address.clone()),
            _ => None,
        };
        Some(Arc::new(Self { server, ..self.clone() }))
    }

    fn server(&self) -> Option<&str> {
        self.server.as_deref()
    }

    fn logged_in(&self, login: Cookies) -> Option<Arc<dyn Site>> {
        Some(Arc::new(Self { login: Some(login), ..self.clone() }))
    }

    /// Someone is logged in with the cookie `made-up-login=yes`, or the token `good`.
    fn account(&self) -> Answer<'_, Account> {
        let address = self.server.clone().unwrap_or_else(|| format!("https://{}.test", self.id()));
        let fine =
            Url::parse(&address).ok().zip(self.login.as_ref()).is_some_and(|(url, login)| {
                login.header(&url).contains("made-up-login=yes")
                    || login.authorization(&url).as_deref() == Some("Bearer good")
            });
        self.after(if fine {
            Ok(Account { name: "ann".into(), premium: false })
        } else {
            Err(Error::LoginRequired.into())
        })
    }

    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        let path = url.strip_prefix(&format!("https://{}.test/", self.id()));
        let link = path.and_then(|path| match path.split_once('/')? {
            ("video", id) => Some(Link::Video(id.into())),
            ("creator", id) => Some(Link::Creator(id.into())),
            ("niche", id) => Some(Link::Niche(id.into())),
            _ => None,
        });
        Box::pin(async { Ok(link) })
    }

    fn home(&self, section: HomeSection, cursor: Option<String>) -> Answer<'_, VideoPage> {
        match section {
            // Like many sites.
            HomeSection::Recommended if self.id() == "gamma" && self.login.is_none() => {
                self.after(Err(CallError::Site(Error::LoginRequired)))
            }
            HomeSection::Recommended => self.page("recommended", cursor),
            HomeSection::Popular => self.page("popular", cursor),
            HomeSection::Newest => self.page("newest", cursor),
        }
    }

    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page(&query.text, cursor)
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        let site = self.id();
        let (words, number) = id.rsplit_once('-').unwrap_or(("a", "0"));
        let number = number.parse().unwrap_or(0);
        if words == "gone" {
            return self.after(Err(CallError::Site(Error::NotFound)));
        }
        let stream = |file: &str, quality| Stream {
            url: format!("asset:///videos/{file}/index.m3u8"),
            protocol: Protocol::Hls,
            quality,
            codec: None,
            headers: vec![Header {
                name: "Referer".into(),
                value: format!("https://{site}.test/"),
            }],
        };
        // The first one does not work, so the app has to try the next one.
        let streams = match number {
            // Here it works.
            _ if words == "adaptive" => vec![stream("av1-1080", Quality::Adaptive)],
            // Can only be downloaded.
            _ if words.starts_with("short") => vec![stream("short", Quality::Height(1280))],
            _ if words == "slow" => vec![stream("slow", Quality::Height(480))],
            // And here none does.
            2 => [
                Quality::Adaptive,
                Quality::Height(1080),
                Quality::Height(720),
                Quality::Height(480),
            ]
            .map(|quality| stream("missing", quality))
            .into(),
            _ => vec![
                stream("missing", Quality::Adaptive),
                stream("av1-1080", Quality::Height(1080)),
                stream("h264-480", Quality::Height(480)),
            ],
        };
        let item = item(site, words, number);
        self.after(Ok(Video {
            url: format!("https://{site}.test/video/{id}"),
            description: Some("What the uploader wrote, in a sentence or two.".into()),
            liked: Some(false),
            view_ticket: None,
            performers: item.creator.iter().cloned().chain([creator(site, "bea", "Bea")]).collect(),
            tags: ["window", "morning", "slow", "one more tag"].map(Into::into).into(),
            related: (100..108).map(|number| self::item(site, "related", number)).collect(),
            niches: if site == "alpha" {
                NICHES[..2].iter().map(|name| niche(name)).collect()
            } else {
                vec![]
            },
            media: match number {
                1 if !words.starts_with("short") => Err(Error::PremiumRequired),
                _ => {
                    // It isn't really one, but the app leaves it out.
                    let has_intro = words.starts_with("short") && site == "beta";
                    let intro = has_intro.then(|| Intro { length: 1000, sound: vec![] });
                    Ok(Media { streams, subtitles: vec![], intro })
                }
            },
            item,
        }))
    }

    fn creator(&self, id: String) -> Answer<'_, Creator> {
        let site = self.id();
        self.after(Ok(Creator {
            url: format!("https://{site}.test/creator/{id}"),
            item: match VIDEOS.iter().map(|v| uploader(site, v.creator)).find(|it| it.id == id) {
                Some(uploader) => uploader,
                None if id == "bea" => creator(site, "bea", "Bea"),
                None => ann(site),
            },
            description: Some("What they say about themselves.".into()),
            videos: Some(UPLOADED),
            subscribers: Some(212_345),
        }))
    }

    fn creator_videos(&self, id: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        if id != "bea" || cursor.is_some() {
            return self.page(&id, cursor);
        }
        // There is a new one every time.
        let first = 1000 - self.asked.fetch_add(1, Ordering::SeqCst);
        let items = (first..first + PAGE).map(|number| VideoItem {
            creator: Some(creator(self.id(), "bea", "Bea")),
            ..item(self.id(), "bea", number)
        });
        self.after(Ok(VideoPage { items: items.collect(), next: None }))
    }

    /// Alpha has the streams in the list, and Beta has to be asked for each video.
    fn shorts(&self, source: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        let words = match source {
            ShortsSource::Everything => "short".into(),
            ShortsSource::Niche(id) | ShortsSource::Creator(id) => format!("short {id}"),
        };
        let page = self.page(&words, cursor);
        Box::pin(async move {
            let page = page.await?;
            let mut items = vec![];
            for item in page.items {
                let video = self.video(item.id.clone()).await?;
                let media = video.media.ok().filter(|_| self.id() == "alpha");
                items.push(Short {
                    item,
                    url: video.url,
                    media,
                    niches: video.niches,
                    liked: None,
                    view_ticket: None,
                });
            }
            Ok(ShortPage { items, next: page.next })
        })
    }

    fn niches(&self, words: Option<String>, _: Option<String>) -> Answer<'_, NichePage> {
        let words = words.unwrap_or_default();
        let items = NICHES.iter().filter(|name| name.to_lowercase().contains(words.as_str()));
        self.after(Ok(NichePage { items: items.map(|name| niche(name)).collect(), next: None }))
    }

    fn niche(&self, id: String) -> Answer<'_, Niche> {
        let niche = NICHES.iter().map(|name| niche(name)).find(|niche| niche.id == id);
        let description = Some("What belongs in it, in a sentence.".into());
        let niche = niche.map(|niche| Niche { description, ..niche });
        self.after(niche.ok_or(CallError::Site(Error::NotFound)))
    }

    fn favourites(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page("favorite", cursor)
    }

    fn set_liked(&self, _: String, _: bool) -> Answer<'_, ()> {
        self.after(Ok(()))
    }

    fn set_subscribed(&self, _: FollowTarget, _: bool) -> Answer<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    fn subscriptions(&self, _: Option<String>) -> Answer<'_, CreatorPage> {
        let site = self.id();
        let names = [("ann", "Ann of Alpha"), ("bea", "Bea"), ("cleo", "Cleo and friends")];
        let items = names.map(|(id, name)| creator(site, id, name)).into();
        self.after(Ok(CreatorPage { items, next: None, missing: vec![] }))
    }

    fn comments(&self, _: String, cursor: Option<String>) -> Answer<'_, CommentPage> {
        let page = cursor.as_deref().unwrap_or("first");
        let mut items: Vec<Comment> = vec![];
        for (number, (author, text)) in COMMENTS.into_iter().enumerate() {
            let reply = text.strip_prefix("> ");
            let parent = reply.and(items.last()).map(|comment| comment.id.clone());
            items.push(Comment {
                id: format!("{page} {number}"),
                parent,
                author: author.into(),
                text: reply.unwrap_or(text).into(),
                posted: Some(1_700_000_000),
                likes: Some(212 / (number as i32 + 1)),
            });
        }
        let next = cursor.is_none().then(|| "second".into());
        self.after(Ok(CommentPage { items, next }))
    }

    /// The parts of a short video, whatever someone asks for. The ones in the app can't be read here.
    fn open<'a>(
        &'a self,
        url: &'a str,
        _: &'a [Header],
    ) -> Answer<'a, (String, Response), RequestError> {
        let parts: [&[u8]; 3] = [
            include_bytes!("../../curiosa-core/src/download/testdata/ts0.ts"),
            include_bytes!("../../curiosa-core/src/download/testdata/ts1.ts"),
            include_bytes!("../../curiosa-core/src/download/testdata/ts2.ts"),
        ];
        let name = url.rsplit('/').next().unwrap_or_default();
        let body = match name {
            "index.m3u8" => {
                let parts = (0..3).map(|part| format!("#EXTINF:1,\n{part}.ts\n"));
                let end = "#EXT-X-ENDLIST\n".to_owned();
                let head = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n".to_owned();
                Some([head].into_iter().chain(parts).chain([end]).collect::<String>().into_bytes())
            }
            "0.ts" | "1.ts" | "2.ts" => {
                Some(parts[usize::from(name.as_bytes()[0] - b'0')].to_vec())
            }
            _ => None,
        };
        let status = if body.is_some() { 200 } else { 404 };
        let body = body.unwrap_or_default().into();
        let answer = (url.into(), Response { status, body, ..Response::default() });
        let is_slow = url.contains("/slow/") && name.ends_with(".ts");
        Box::pin(async move {
            tokio::time::sleep(Duration::from_secs(if is_slow { 15 } else { 0 })).await;
            self.after(Ok(answer)).await
        })
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        let video = match url.rsplit('/').next().unwrap_or_default() {
            "slow" => {
                return Box::pin(async {
                    let _slow = Slow;
                    std::future::pending().await
                });
            }
            "panic" => return Box::pin(async { panic!("on purpose") }),
            name => match name.strip_prefix("short-") {
                Some(number) => number.parse().ok().and_then(|number: usize| SHORTS.get(number)),
                None => name.parse().ok().and_then(|number: usize| VIDEOS.get(number)),
            },
        };
        let picture = video.map(|video| video.picture.to_vec());
        self.after(picture.ok_or(RequestError::Status(404)))
    }
}

#[cfg(test)]
pub use tests::{Changes, core};

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Instant;

    use curiosa_core::Library;

    use super::*;
    use crate::run::Listener;

    /// The core with the made-up sites, and an empty library.
    pub fn core() -> crate::core::Core {
        let library = Library::in_memory().unwrap();
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::SeqCst);
        let name = format!("curiosa-android-{}-{number}", std::process::id());
        let downloads = std::env::temp_dir().join(name);
        crate::core::Core::new(curiosa_core::Core::with_sites(sites(), library), downloads)
    }

    /// Waits for what a listener is told.
    pub struct Changes(Sender<()>, Receiver<()>);

    impl Default for Changes {
        fn default() -> Self {
            let (sender, receiver) = channel();
            Self(sender, receiver)
        }
    }

    struct Sending(Sender<()>);

    impl Listener for Sending {
        fn changed(&self) {
            _ = self.0.send(());
        }
    }

    impl Changes {
        pub fn listener(&self) -> Arc<dyn Listener> {
            Arc::new(Sending(self.0.clone()))
        }

        /// Tries again after every change, until there is something.
        pub fn wait<T>(&self, mut read: impl FnMut() -> Option<T>) -> T {
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                if let Some(value) = read() {
                    return value;
                }
                let left = end.saturating_duration_since(Instant::now());
                self.1.recv_timeout(left).expect("nothing changed");
            }
        }
    }
}
