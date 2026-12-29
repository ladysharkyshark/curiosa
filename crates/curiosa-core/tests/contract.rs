//! What every plugin in `plugins` has to do right, on saved pages of its site.
//!
//! A plugin's `tests/site.json` names a video and a creator that the saved pages have, and says which
//! file answers which addresses: the first one whose `url` is the start of the address. Everything
//! else is a 404. Those with `"login": true` only answer someone who is logged in. A page can have a
//! `status`, and then it needs no file. One with `post` only answers a POST that has this in its body, and
//! one with `method` only this method, such as `Put`.
//!
//! With `"follows-end": true`, the site doesn't list everyone that someone follows, so the plugin has to send
//! each change of that.
//!
//! For a plugin whose server is in its settings, `server` is the address that someone entered.

#[path = "common/capture.rs"]
mod capture;
mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use curiosa_core::types::{
    Block, ChosenFilter, CreatorItem, Error, Features, FollowTarget, HomeSection, Link, Method,
    Query, RequestError, SettingKind, ShortsSource, Sort, VideoItem, VideoPage,
};
use curiosa_core::{
    CallError, Cookie, Cookies, Engine, Fetch, Plugin, Request, Response, Runtime, SettingValue,
};
use futures_util::future::join_all;
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use url::Url;

/// How the site behaves.
#[derive(Clone, Copy, Debug, Default)]
enum Mood {
    #[default]
    Fine,
    Offline,
    Status(u16),
    /// Refuses everything after so many requests.
    RefusesAfter(usize),
    /// Every page has only this.
    Says(&'static str),
    /// The same, with the status of a refusal.
    Refuses(&'static str),
    /// Pages end after so many thousandths.
    Cut(usize),
    /// Every digit is a long row of them.
    HugeNumbers,
    /// Without these characters.
    Without(char),
}

struct Page {
    url: String,
    /// Only for someone who is logged in.
    login: bool,
    /// Only for a POST with this in it.
    post: Option<String>,
    method: Option<String>,
    status: u16,
    body: String,
}

struct Saved {
    /// The site takes tokens, so it is an API and says when there is none.
    tokens: AtomicBool,
    pages: Vec<Page>,
    mood: std::sync::Mutex<Mood>,
    requests: std::sync::Mutex<Vec<Url>>,
}

impl Fetch for Saved {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        let token = request.cookies.authorization(&request.url);
        let logged_in = token.as_deref() == Some("Bearer 1")
            || request.cookies.header(&request.url).contains("test-login=1");
        let mut pages = self.pages.iter().filter(|page| logged_in || !page.login);
        let sent = String::from_utf8_lossy(&request.body).into_owned();
        let is_post = request.method == Method::Post;
        let page = pages.find(|page| {
            let fits = page.post.as_ref().is_none_or(|post| is_post && sent.contains(post));
            let method = format!("{:?}", request.method);
            let fits = fits && page.method.as_ref().is_none_or(|wanted| method.contains(wanted));
            fits && request.url.as_str().starts_with(&page.url)
        });
        let before = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.url);
            requests.len() - 1
        };
        let refused = !logged_in && self.tokens.load(Ordering::Relaxed);
        let found = page.map_or(if refused { 401 } else { 404 }, |page| page.status);
        let page = page.filter(|page| page.status == 200).map(|page| page.body.as_str());
        let (status, body) = match (*self.mood.lock().unwrap(), page) {
            (Mood::Offline, _) => {
                return Box::pin(async { Err(RequestError::Network("offline".into())) });
            }
            (Mood::Status(status), _) => (status, String::new()),
            (Mood::RefusesAfter(count), _) if before >= count => (403, String::new()),
            (Mood::Says(text), _) => (200, text.into()),
            (Mood::Refuses(text), _) => (403, text.into()),
            (_, None) => (found, String::new()),
            (Mood::Fine | Mood::RefusesAfter(_), Some(page)) => (200, page.into()),
            (Mood::Cut(part), Some(page)) => {
                (200, page[..page.floor_char_boundary(page.len() * part / 1000)].into())
            }
            (Mood::HugeNumbers, Some(page)) => {
                let digits = |c: char| if c.is_ascii_digit() { "99999999" } else { "" };
                (200, page.chars().flat_map(|c| [c.to_string(), digits(c).into()]).collect())
            }
            (Mood::Without(char), Some(page)) => (200, page.replace(char, "")),
        };
        let body = body.into_bytes().into();
        Box::pin(async move { Ok(Response { status, body, ..Response::default() }) })
    }
}

/// The functions that return lists of videos.
#[derive(Clone, Copy, Debug)]
enum List {
    Home(HomeSection),
    /// With a login.
    OwnHome,
    Search,
    Creator,
    Favourites,
    NewVideos,
    WatchHistory,
    AiVideos,
    Shorts,
}

struct Site {
    folder: String,
    /// With a login if nothing works without one.
    plugin: Plugin,
    saved: Arc<Saved>,
    video: (String, String),
    creator: (String, String),
    /// Only for sites that have niches.
    niche: (String, String),
    follows_end: bool,
}

impl Site {
    fn set(&self, mood: Mood) {
        *self.saved.mood.lock().unwrap() = mood;
        self.requests();
    }

    /// The addresses since the last time.
    fn requests(&self) -> Vec<Url> {
        std::mem::take(&mut self.saved.requests.lock().unwrap())
    }

    fn has(&self, feature: Features) -> bool {
        self.plugin.info().features.contains(feature)
    }

    fn lists(&self) -> impl Iterator<Item = List> {
        let lists = [
            (List::Home(HomeSection::Recommended), Features::RECOMMENDED),
            (List::Home(HomeSection::Popular), Features::POPULAR),
            (List::Home(HomeSection::Newest), Features::NEWEST),
            (List::OwnHome, Features::RECOMMENDED),
            (List::Search, Features::SEARCH),
            (List::Creator, Features::CREATORS),
            (List::Favourites, Features::FAVOURITES),
            (List::NewVideos, Features::NEW_VIDEOS),
            (List::WatchHistory, Features::WATCH_HISTORY),
            (List::AiVideos, Features::AI_VIDEOS),
            (List::Shorts, Features::SHORTS),
        ];
        lists.into_iter().filter(|(_, feature)| self.has(*feature)).map(|(list, _)| list)
    }

    async fn list(&self, list: List, cursor: Option<String>) -> Result<VideoPage, CallError> {
        match list {
            List::Home(section) => self.plugin.home(section, cursor).await,
            List::OwnHome => self.with_login("1").home(HomeSection::Recommended, cursor).await,
            List::Search => self.plugin.search(query("a"), cursor).await,
            List::Creator => self.plugin.creator_videos(self.creator.0.clone(), cursor).await,
            List::Favourites => self.with_login("1").favourites(cursor).await,
            List::NewVideos => self.with_login("1").new_videos(cursor).await,
            List::WatchHistory => self.with_login("1").watch_history(cursor).await,
            List::AiVideos => self.plugin.ai_videos(cursor).await,
            List::Shorts => {
                let page = self.plugin.shorts(ShortsSource::Everything, cursor).await?;
                assert!(page.items.iter().all(|short| short.url.starts_with("https://")));
                let items = page.items.into_iter().map(|short| short.item).collect();
                Ok(VideoPage { items, next: page.next })
            }
        }
    }

    /// The plugin for someone with a login, which the site only accepts if it is `1`.
    fn with_login(&self, value: &str) -> Plugin {
        if let (Some(_), Some(server)) = (&self.plugin.info().token_page, self.plugin.server()) {
            return self.plugin.logged_in(Cookies::with_token(server, value));
        }
        let cookies = self.plugin.info().site_hosts.iter().map(|host| Cookie {
            name: "test-login".into(),
            value: value.into(),
            domain: host.trim_start_matches("*.").into(),
            host_only: false,
            path: "/".into(),
            expires: None,
        });
        self.plugin.logged_in(Cookies::of(&cookies.collect::<Vec<_>>(), Engine::Firefox))
    }

    /// Calls everything that needs a login.
    async fn call_account(&self, plugin: &Plugin) -> Vec<(&'static str, Result<(), CallError>)> {
        let mut results = Vec::new();
        if self.has(Features::ACCOUNT) {
            results.push(("account", plugin.account().await.map(drop)));
        }
        if self.has(Features::FAVOURITES) {
            results.push(("favourites", plugin.favourites(None).await.map(drop)));
        }
        if self.has(Features::SUBSCRIPTIONS) {
            results.push(("subscriptions", plugin.subscriptions(None).await.map(drop)));
        }
        if self.has(Features::NICHES | Features::ACCOUNT) {
            let niches = plugin.followed_niches(None).await;
            results.push(("followed_niches", niches.map(drop)));
        }
        if self.has(Features::NEW_VIDEOS) {
            results.push(("new_videos", plugin.new_videos(None).await.map(drop)));
        }
        if self.has(Features::WATCH_HISTORY) {
            results.push(("watch_history", plugin.watch_history(None).await.map(drop)));
        }
        results
    }

    /// Calls everything that the plugin says it can do.
    async fn call_everything(&self) -> Vec<(&'static str, Result<(), CallError>)> {
        let (plugin, video, creator) = (&self.plugin, &self.video.0, &self.creator.0);
        let mut results = vec![("video", plugin.video(video.clone()).await.map(drop))];
        for list in self.lists() {
            let name = match list {
                List::Home(_) => "home",
                List::Search => "search",
                List::Creator => "creator_videos",
                List::AiVideos => "ai_videos",
                List::Shorts => "shorts",
                // Below, with the rest of the account.
                List::OwnHome | List::Favourites | List::NewVideos | List::WatchHistory => continue,
            };
            results.push((name, self.list(list, None).await.map(drop)));
        }
        if self.has(Features::CREATORS) {
            results.push(("creator", plugin.creator(creator.clone()).await.map(drop)));
        }
        if self.has(Features::NICHES) {
            let source = ShortsSource::Niche(self.niche.0.clone());
            results.push(("shorts", plugin.shorts(source, None).await.map(drop)));
            results.push(("niches", plugin.niches(None, None).await.map(drop)));
            results.push(("niche", plugin.niche(self.niche.0.clone()).await.map(drop)));
        }
        if self.has(Features::CREATOR_SHORTS) {
            let source = ShortsSource::Creator(creator.clone());
            results.push(("shorts", plugin.shorts(source, None).await.map(drop)));
        }
        if self.has(Features::COMMENTS) {
            results.push(("comments", plugin.comments(video.clone(), None).await.map(drop)));
        }
        results.extend(self.call_account(&self.with_login("1")).await);
        results
    }
}

/// One for each plugin. The tests share them and take turns, because compiling takes longest.
async fn sites() -> MutexGuard<'static, Vec<Site>> {
    static SITES: Mutex<Vec<Site>> = Mutex::const_new(Vec::new());
    let mut sites = SITES.lock().await;
    if sites.is_empty() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let folders = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
        let folders = folders.filter(|folder| folder.join("Cargo.toml").exists());
        let runtime = Runtime::new().unwrap();
        *sites = join_all(folders.map(|folder| load(&runtime, folder))).await;
    }
    assert!(!sites.is_empty());
    // A failed test can leave something behind.
    sites.iter().for_each(|site| site.set(Mood::Fine));
    sites
}

async fn load(runtime: &Runtime, folder: PathBuf) -> Site {
    let name = folder.file_name().unwrap().to_str().unwrap().to_owned();
    let wasm = common::build(&format!("plugin-{name}"), &name);
    let read = |name: &str| {
        let file = folder.join("tests").join(name);
        std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file:?}: {error}"))
    };
    let site: Value = serde_json::from_str(&read("site.json")).unwrap();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let pair = |value: &Value| (text(&value["id"]), text(&value["url"]));
    let page = |page: &Value| Page {
        url: text(&page["url"]),
        login: page["login"] == true,
        post: page["post"].as_str().map(Into::into),
        method: page["method"].as_str().map(Into::into),
        status: page["status"].as_u64().map_or(200, |status| status.try_into().unwrap()),
        body: page["file"].as_str().map_or(String::new(), |file| {
            text(&page["before"]) + &read(file) + &text(&page["after"])
        }),
    };
    let saved = Arc::new(Saved {
        tokens: AtomicBool::new(false),
        pages: site["pages"].as_array().unwrap().iter().map(page).collect(),
        mood: Default::default(),
        requests: Default::default(),
    });
    let plugin = runtime.load(wasm, saved.clone()).await.unwrap();
    saved.tokens.store(plugin.info().token_page.is_some(), Ordering::Relaxed);
    let server = plugin.info().settings.iter().find(|s| matches!(s.kind, SettingKind::Server));
    let server = server.map(|s| (s.id.clone(), SettingValue::Server(text(&site["server"]))));
    let plugin = plugin.with_settings(&server.into_iter().collect());
    let (video, creator) = (pair(&site["video"]), pair(&site["creator"]));
    let niche = pair(&site["niche"]);
    let follows_end = site["follows-end"] == true;
    let mut site = Site { folder: name, plugin, saved, video, creator, niche, follows_end };
    if site.has(Features::NEEDS_ACCOUNT) {
        site.plugin = site.with_login("1");
    }
    site
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// What a plugin's bug looks like.
fn is_bug(error: &CallError) -> bool {
    !matches!(error, CallError::Site(_))
}

fn check_text(text: &str) {
    assert!(!text.trim().is_empty());
    for escaped in ["&amp;", "&quot;", "&#", "&lt;"] {
        assert!(!text.contains(escaped), "{text}");
    }
}

fn check_creator(creator: &CreatorItem) {
    assert!(!creator.id.is_empty());
    check_text(&creator.name);
}

fn check_item(item: &VideoItem) {
    assert!(!item.id.is_empty());
    check_text(&item.title);
    // The core removes pictures from hosts that the plugin doesn't declare.
    assert!(item.thumbnail.is_some(), "no picture for {}", item.id);
    assert!(item.rating.is_none_or(|rating| rating <= 100));
    assert!(item.uploaded.is_none_or(|uploaded| uploaded <= now()));
    item.creator.iter().for_each(check_creator);
}

fn check_page(page: &VideoPage) {
    assert!(!page.items.is_empty());
    page.items.iter().for_each(check_item);
    let ids: HashSet<_> = page.items.iter().map(|item| &item.id).collect();
    assert_eq!(ids.len(), page.items.len(), "a video is there twice");
}

#[tokio::test]
async fn describes_itself() {
    for site in sites().await.iter() {
        let info = site.plugin.info();
        assert_eq!(site.folder, info.id);
        assert!(info.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        check_text(&info.name);
        for host in info.site_hosts.iter().chain(&info.media_hosts) {
            let name = host.strip_prefix("*.").unwrap_or(host);
            assert!(name.contains('.') && !name.contains('*'), "{host} is too much");
        }
        let sorts: HashSet<_> = info.sorts.iter().map(|sort| format!("{sort:?}")).collect();
        assert_eq!(sorts.len(), info.sorts.len());
        let filters: HashSet<_> = info.filters.iter().map(|filter| &filter.id).collect();
        assert_eq!(filters.len(), info.filters.len());
        assert!(info.filters.iter().all(|filter| !filter.options.is_empty()));
        // The app can only tell whether a login works by asking who it is.
        let needs = Features::FAVOURITES
            | Features::SUBSCRIPTIONS
            | Features::NEW_VIDEOS
            | Features::WATCH_HISTORY
            | Features::NEEDS_ACCOUNT;
        assert!(site.has(Features::ACCOUNT) || !info.features.intersects(needs));
        assert!(site.requests().is_empty());
    }
}

#[tokio::test]
async fn lists_videos() {
    for site in sites().await.iter() {
        let mut items = Vec::new();
        for list in site.lists() {
            let first = site.list(list, None).await.unwrap();
            check_page(&first);
            if let List::AiVideos = list {
                assert!(first.items.iter().all(|item| item.ai));
            }
            let asked = site.requests();
            if let Some(cursor) = first.next {
                let second = site.list(list, Some(cursor.clone())).await.unwrap();
                check_page(&second);
                let again = |url: &Url| asked.contains(url);
                // An account may have to be switched to a section of the site before each page.
                let same = match list {
                    // And PornHub only gives more Shorties to someone who has just loaded their page.
                    List::OwnHome | List::Shorts => site.requests().iter().all(again),
                    _ => site.requests().iter().any(again),
                };
                assert!(!same && second.next != Some(cursor), "the first page of {list:?} again");
            }
            items.extend(first.items);
        }
        // What is in the lists can be opened.
        for item in items {
            let _ = site.plugin.video(item.id.clone()).await;
            assert!(!site.requests().is_empty(), "refuses the video {}", item.id);
            if let (Some(creator), true) = (item.creator, site.has(Features::CREATORS)) {
                let _ = site.plugin.creator(creator.id.clone()).await;
                assert!(!site.requests().is_empty(), "refuses the creator {}", creator.id);
            }
        }
    }
}

#[tokio::test]
async fn shows_a_video() {
    for site in sites().await.iter() {
        let (id, _) = &site.video;
        let video = site.plugin.video(id.clone()).await.unwrap();
        assert_eq!(video.item.id, *id);
        check_item(&video.item);
        video.related.iter().for_each(check_item);
        video.performers.iter().for_each(check_creator);
        video.tags.iter().for_each(|tag| check_text(tag));
        let link = site.plugin.parse_url(&video.url).await.unwrap();
        assert!(matches!(link, Some(Link::Video(link)) if link == *id), "{}", video.url);
        let streams = video.media.unwrap().streams;
        assert!(!streams.is_empty());
        let urls: HashSet<_> = streams.iter().map(|stream| &stream.url).collect();
        assert_eq!(urls.len(), streams.len(), "a stream is there twice");
    }
}

#[tokio::test]
async fn shows_a_creator_and_comments() {
    for site in sites().await.iter() {
        if site.has(Features::CREATORS) {
            let (id, _) = &site.creator;
            let creator = site.plugin.creator(id.clone()).await.unwrap();
            assert_eq!(creator.item.id, *id);
            check_creator(&creator.item);
            creator.description.iter().for_each(|text| check_text(text));
            let link = site.plugin.parse_url(&creator.url).await.unwrap();
            assert!(matches!(link, Some(Link::Creator(link)) if link == *id), "{}", creator.url);
        }
        if site.has(Features::COMMENTS) {
            let comments = site.plugin.comments(site.video.0.clone(), None).await.unwrap().items;
            assert!(!comments.is_empty());
            comments.iter().for_each(|comment| check_text(&comment.text));
            let ids: HashSet<_> = comments.iter().map(|comment| &comment.id).collect();
            assert_eq!(ids.len(), comments.len(), "a comment is there twice");
            let known = |parent: &String| ids.contains(parent);
            assert!(comments.iter().filter_map(|c| c.parent.as_ref()).all(known));
        }
    }
}

#[tokio::test]
async fn shows_niches() {
    for site in sites().await.iter().filter(|site| site.has(Features::NICHES)) {
        let (id, url) = &site.niche;
        let link = site.plugin.parse_url(url).await.unwrap();
        assert!(matches!(link, Some(Link::Niche(link)) if link == *id));
        let niche = site.plugin.niche(id.clone()).await.unwrap();
        assert_eq!(niche.id, *id);
        check_text(&niche.name);
        assert!(niche.picture.is_some() && niche.members.is_some());

        let first = site.plugin.niches(None, None).await.unwrap();
        let searched = site.plugin.niches(Some("a & b".into()), None).await.unwrap();
        let query = site.requests().pop().unwrap();
        assert!(query.query_pairs().any(|(_, value)| value == "a & b"), "{query}");
        for niche in first.items.iter().chain(&searched.items) {
            check_text(&niche.name);
            let _ = site.plugin.niche(niche.id.clone()).await;
            assert!(!site.requests().is_empty(), "refuses the niche {}", niche.id);
        }
        assert!(!first.items.is_empty());

        let mut sources = vec![ShortsSource::Niche(id.clone())];
        if site.has(Features::CREATOR_SHORTS) {
            sources.push(ShortsSource::Creator(site.creator.0.clone()));
        }
        for source in sources {
            let page = site.plugin.shorts(source, None).await.unwrap();
            assert!(!page.items.is_empty());
            page.items.iter().for_each(|short| check_item(&short.item));
            let niches = page.items.iter().flat_map(|short| &short.niches);
            niches.for_each(|niche| check_text(&niche.name));
        }
    }
}

#[tokio::test]
async fn shows_an_account() {
    for site in sites().await.iter().filter(|site| site.has(Features::ACCOUNT)) {
        let plugin = site.with_login("1");
        check_text(&plugin.account().await.unwrap().name);
        if site.has(Features::NICHES) {
            let (mut cursor, mut ids) = (None, HashSet::new());
            for page in 0.. {
                assert!(page < 10, "the followed niches never end");
                let page = plugin.followed_niches(cursor).await.unwrap();
                for niche in page.items {
                    check_text(&niche.name);
                    assert!(ids.insert(niche.id.clone()), "{} is there twice", niche.id);
                }
                cursor = page.next;
                if cursor.is_none() {
                    break;
                }
            }
            assert!(ids.len() > 1, "only reads the first page");
        }
        if site.has(Features::SUBSCRIPTIONS) {
            let (mut cursor, mut ids) = (None, HashSet::new());
            for page in 0.. {
                assert!(page < 10, "the subscriptions never end");
                let page = plugin.subscriptions(cursor.clone()).await.unwrap();
                assert!(page.missing.is_empty(), "can't read {:?}", page.missing);
                for creator in page.items {
                    check_creator(&creator);
                    assert!(ids.insert(creator.id.clone()), "{} is there twice", creator.id);
                    if site.has(Features::CREATORS) {
                        site.requests();
                        let _ = plugin.creator(creator.id.clone()).await;
                        assert!(!site.requests().is_empty(), "refuses {}", creator.id);
                    }
                }
                assert!(page.next.is_none() || page.next != cursor);
                cursor = page.next;
                if cursor.is_none() {
                    break;
                }
            }
            assert!(!ids.is_empty());
        }
    }
}

/// Otherwise the app would keep a login that stopped working, and show an empty list.
#[tokio::test]
async fn notices_when_nobody_is_logged_in() {
    for site in sites().await.iter() {
        for (name, result) in site.call_account(&site.with_login("old")).await {
            let noticed = matches!(result, Err(CallError::Site(Error::LoginRequired)));
            assert!(noticed, "{}: {name}: {result:?}", site.folder);
        }
    }
}

#[tokio::test]
async fn tells_the_site_what_someone_does() {
    for site in sites().await.iter() {
        let video = &site.video.0;
        let report = async |plugin: &Plugin| {
            let mut results = Vec::new();
            if site.has(Features::REPORT_WATCHED) {
                results.push(plugin.report_watched(video.clone(), 60, Some(600)).await);
            }
            if site.has(Features::REPORT_VIEW) {
                results.push(plugin.report_view(video.clone(), None).await);
            }
            if site.has(Features::SET_LIKED) {
                results.push(plugin.set_liked(video.clone(), true).await);
                results.push(plugin.set_liked(video.clone(), false).await);
            }
            if site.has(Features::SET_SUBSCRIBED) {
                let creator = FollowTarget::Creator(site.creator.0.clone());
                results.push(plugin.set_subscribed(creator.clone(), true).await);
                results.push(plugin.set_subscribed(creator.clone(), false).await);
                if site.has(Features::NICHES) {
                    let niche = FollowTarget::Niche(site.niche.0.clone());
                    results.push(plugin.set_subscribed(niche.clone(), true).await);
                    results.push(plugin.set_subscribed(niche, false).await);
                }
            }
            results
        };
        let results = report(&site.with_login("1")).await;
        assert!(results.iter().all(|result| result.is_ok()), "{results:?}");
        assert!(site.requests().len() >= results.len());
        if site.follows_end {
            let plugin = site.with_login("1");
            for (id, follows) in
                [(&*site.creator.0, true), (&*site.creator.0, false), ("gone", false)]
            {
                site.requests();
                plugin.set_subscribed(FollowTarget::Creator(id.into()), follows).await.unwrap();
                let sent = site.requests().iter().any(|url| url.path().ends_with(id));
                assert!(sent, "{}: doesn't send that {id} is followed: {follows}", site.folder);
            }
            let gone = plugin.set_subscribed(FollowTarget::Creator("gone".into()), true).await;
            assert!(gone.is_err(), "{}: follows someone who is gone", site.folder);
        }
        if site.has(Features::SET_SUBSCRIBED) && site.has(Features::NICHES) {
            let (mut cursor, mut niches) = (None, vec![]);
            loop {
                let page = site.with_login("1").followed_niches(cursor).await.unwrap();
                niches.extend(page.items);
                cursor = page.next;
                if cursor.is_none() {
                    break;
                }
            }
            for niche in niches {
                let count = async |follows| {
                    let plugin = site.with_login("1");
                    site.requests();
                    let niche = FollowTarget::Niche(niche.id.clone());
                    plugin.set_subscribed(niche, follows).await.unwrap();
                    site.requests().len()
                };
                let (same, other) = (count(true).await, count(false).await);
                assert!(other > same, "doesn't know that {} is followed", niche.id);
            }
        }
        if site.has(Features::SET_LIKED) || site.has(Features::REPORT_VIEW) {
            let page = site.with_login("1").video(video.clone()).await.unwrap();
            let knows = page.liked.is_some() || !site.has(Features::SET_LIKED);
            assert!(knows, "{}: nobody knows if it is liked", site.folder);
            if site.has(Features::REPORT_VIEW) {
                site.requests();
                assert!(page.view_ticket.is_some());
                let plugin = site.with_login("1");
                assert!(plugin.report_view(video.clone(), page.view_ticket).await.is_ok());
                assert_eq!(site.requests().len(), 1, "it doesn't need the page again");
            }
        }
        for result in report(&site.with_login("old")).await {
            assert!(matches!(result, Err(CallError::Site(Error::LoginRequired))), "{result:?}");
        }
        site.set(Mood::Status(500));
        assert!(report(&site.with_login("1")).await.iter().all(|result| result.is_err()));
        site.set(Mood::Fine);
    }
}

#[tokio::test]
async fn recognises_only_its_own_addresses() {
    for site in sites().await.iter() {
        let ((video, video_url), (creator, creator_url)) = (&site.video, &site.creator);
        let link = site.plugin.parse_url(video_url).await.unwrap();
        assert!(matches!(link, Some(Link::Video(id)) if id == *video));
        if site.has(Features::CREATORS) {
            let link = site.plugin.parse_url(creator_url).await.unwrap();
            assert!(matches!(link, Some(Link::Creator(id)) if id == *creator));
        }

        let mut others: Vec<String> =
            ["", "nonsense", "https://", "https:///", "🦀", "https://🦀/🦀", "javascript:1"]
                .map(Into::into)
                .into();
        for url in [video_url, creator_url] {
            let (host, path) = url.strip_prefix("https://").unwrap().split_once('/').unwrap();
            let domain = host.strip_prefix("www.").unwrap_or(host);
            others.push(format!("https://evil.test/{path}"));
            others.push(format!("https://evil{domain}/{path}"));
            others.push(format!("https://{host}.evil.test/{path}"));
            others.push(format!("https://evil.test/{host}/{path}"));
        }
        for url in others {
            assert!(site.plugin.parse_url(&url).await.unwrap().is_none(), "{url}");
        }
        assert!(site.requests().is_empty());
    }
}

/// Nothing from outside may end up in an address where it means something else.
#[tokio::test]
async fn refuses_broken_ids_and_cursors() {
    let refused = |result: Result<(), CallError>| {
        matches!(result, Err(CallError::Site(Error::NotFound | Error::Unsupported)))
    };
    for site in sites().await.iter() {
        let (plugin, video, creator) = (&site.plugin, &site.video.0, &site.creator.0);
        for id in [video, creator] {
            let start = id.rsplit_once('/').map_or(String::new(), |(start, _)| format!("{start}/"));
            let broken = ["", " ", "..", ".", "%2e%2E", "a?b=c", "a&b=c", "a#b", "a/../b", "🦀"];
            let broken = broken.iter().map(|end| format!("{start}{end}"));
            for id in broken.chain([format!("{id}/../a"), format!("/{id}"), format!("{id}?a")]) {
                assert!(refused(plugin.video(id.clone()).await.map(drop)), "the video {id}");
                if site.has(Features::COMMENTS) {
                    let comments = plugin.comments(id.clone(), None).await;
                    assert!(refused(comments.map(drop)), "comments on {id}");
                }
                if site.has(Features::CREATORS) {
                    let creator = plugin.creator(id.clone()).await;
                    assert!(refused(creator.map(drop)), "the creator {id}");
                    let videos = plugin.creator_videos(id.clone(), None).await;
                    assert!(refused(videos.map(drop)), "videos of {id}");
                }
            }
        }
        for cursor in ["", "x", "-1", "99999999999999999999", "1&a=b", "1/../2", "🦀"] {
            for list in site.lists() {
                let page = site.list(list, Some(cursor.into())).await;
                assert!(refused(page.map(drop)), "{list:?} from {cursor:?}");
            }
            if site.has(Features::SUBSCRIPTIONS) {
                let page = site.with_login("1").subscriptions(Some(cursor.into())).await;
                assert!(refused(page.map(drop)), "subscriptions from {cursor:?}");
            }
        }
        assert!(site.requests().is_empty());
        // Some sites have all comments on one page.
        if site.has(Features::COMMENTS) {
            let page = plugin.comments(video.clone(), Some("x".into())).await;
            assert!(!page.is_err_and(|error| is_bug(&error)));
        }
    }
}

#[tokio::test]
async fn searches_for_the_words() {
    for site in sites().await.iter().filter(|site| site.has(Features::SEARCH)) {
        for words in
            ["two words", "a&b=c#d?e", "100% +1", "ü 🦀 \"x\"", "a/b", &"long ".repeat(200)]
        {
            let words = words.trim();
            site.plugin.search(query(words), None).await.unwrap();
            for url in site.requests() {
                let in_query = url.query_pairs().any(|(_, value)| value == words);
                // A path has no `+` for spaces, so only `%20` counts there.
                let path = url.path().replace('+', "%2B");
                let in_path = path.split('/').any(|part| {
                    let part = format!("a={part}");
                    url::form_urlencoded::parse(part.as_bytes()).any(|(_, part)| part == words)
                });
                assert!(in_query || in_path, "{words} is not in {url}");
            }
        }
        site.plugin.search(query(""), None).await.map(drop).unwrap_or_else(|error| {
            assert!(!is_bug(&error), "{error}");
        });
    }
}

/// Everything that a plugin says it can filter or sort by has to reach the site.
#[tokio::test]
async fn uses_every_filter() {
    for site in sites().await.iter().filter(|site| site.has(Features::SEARCH)) {
        let info = site.plugin.info();
        let plain = query("a");
        let mut queries = vec![("nothing".to_owned(), plain.clone())];
        for sort in info.sorts.iter().filter(|sort| **sort != Sort::Relevance) {
            queries.push((format!("{sort:?}"), Query { sort: Some(*sort), ..plain.clone() }));
        }
        let week = now() - 6 * 24 * 60 * 60;
        for (feature, query) in [
            (Features::MIN_DURATION, Query { min_duration: Some(600), ..plain.clone() }),
            (Features::MAX_DURATION, Query { max_duration: Some(600), ..plain.clone() }),
            (Features::UPLOADED_AFTER, Query { uploaded_after: Some(week), ..plain.clone() }),
            (Features::MIN_HEIGHT, Query { min_height: Some(1080), ..plain.clone() }),
        ] {
            if site.has(feature) {
                queries.push((format!("{feature:?}"), query));
            }
        }
        for filter in &info.filters {
            for option in &filter.options {
                let chosen = ChosenFilter { filter: filter.id.clone(), choice: option.id.clone() };
                let query = Query { filters: vec![chosen], ..plain.clone() };
                queries.push((format!("{} {}", filter.id, option.id), query));
            }
        }
        let mut seen: Vec<(String, Vec<Url>)> = Vec::new();
        for (name, query) in queries {
            site.requests();
            site.plugin.search(query, None).await.unwrap();
            let mut requests = site.requests();
            requests.sort();
            if let Some((other, _)) = seen.iter().find(|(_, other)| *other == requests) {
                panic!("{}: {name} asks for the same as {other}", info.id);
            }
            seen.push((name, requests));
        }
    }
}

/// An empty list would look as if there was nothing.
#[tokio::test]
async fn says_when_the_site_does_not_work() {
    let moods = [
        Mood::Offline,
        Mood::Status(403),
        Mood::Status(429),
        Mood::Status(500),
        Mood::Says(""),
        Mood::Says("{}"),
        Mood::Says("<!DOCTYPE html><title>Just a moment...</title>"),
    ];
    for site in sites().await.iter() {
        for mood in moods {
            site.set(mood);
            for (name, result) in site.call_everything().await {
                let id = &site.plugin.info().id;
                let error = result.expect_err(&format!("{id}: {name} is fine with {mood:?}"));
                assert!(!is_bug(&error), "{id}: {name} with {mood:?}: {error}");
            }
        }
        site.set(Mood::Status(404));
        for (name, result) in site.call_everything().await {
            if ["video", "creator"].contains(&name) {
                let missing = matches!(result, Err(CallError::Site(Error::NotFound)));
                assert!(missing, "{name}: {result:?}");
            }
        }
    }
}

/// The page with the check can also come as an error.
#[tokio::test]
async fn recognises_a_check_in_a_refusal() {
    for site in sites().await.iter().filter(|site| site.plugin.info().id == "pornhub") {
        site.set(Mood::Refuses(r#"<body onload="go()"></body>"#));
        let video = site.plugin.video(site.video.0.clone()).await;
        let is_check = matches!(video, Err(CallError::Site(Error::Blocked(Block::Challenge))));
        assert!(is_check, "{video:?}");
        site.set(Mood::Fine);
    }
}

/// Nobody asked for this list just now, so it isn't worth another request.
#[tokio::test]
async fn stops_reading_ai_videos_at_a_refusal() {
    for site in sites().await.iter().filter(|site| site.has(Features::AI_VIDEOS)) {
        site.plugin.ai_videos(None).await.unwrap();
        for count in 0..site.requests().len() {
            site.set(Mood::RefusesAfter(count));
            let result = site.plugin.ai_videos(None).await;
            assert!(matches!(result, Err(CallError::Site(Error::Request(_)))), "{result:?}");
            assert_eq!(site.requests().len(), count + 1);
        }
        site.set(Mood::Fine);
    }
}

/// How many places the site gets in lists depends on it.
#[tokio::test]
async fn knows_how_many_videos_there_are() {
    for site in sites().await.iter().filter(|site| site.has(Features::LIBRARY_SIZE)) {
        assert!(site.plugin.library_size().await.unwrap() > 0);
        let asked = site.requests();
        assert!(asked.len() <= 1);
        if asked.is_empty() {
            continue;
        }
        let strange = ["", "{}", "null", "[[[", "🦀"].map(Mood::Says);
        for mood in strange.into_iter().chain([Mood::Offline, Mood::Status(500), Mood::Cut(500)]) {
            site.set(mood);
            let error = site.plugin.library_size().await.unwrap_err();
            assert!(!is_bug(&error), "{mood:?}: {error}");
        }
        site.set(Mood::Fine);
    }
}

#[tokio::test]
async fn never_crashes_on_strange_pages() {
    let strange = [Mood::HugeNumbers, Mood::Says("null"), Mood::Says("[[["), Mood::Says("🦀")];
    let without = ['"', '>', '<', '/', ':', ' '].map(Mood::Without);
    let cut = (0..1000).step_by(25).map(Mood::Cut);
    let moods: Vec<_> = strange.into_iter().chain(without).chain(cut).collect();
    for site in sites().await.iter() {
        for mood in &moods {
            site.set(*mood);
            for (name, result) in site.call_everything().await {
                let id = &site.plugin.info().id;
                if let Err(error) = result {
                    assert!(!is_bug(&error), "{id}: {name} with {mood:?}: {error}");
                }
            }
        }
    }
}

/// People share their logs. The core only shows a part of each address, so this is about what the
/// plugins add.
#[tokio::test]
async fn logs_nothing_about_what_someone_watches() {
    for site in sites().await.iter() {
        let mut private = HashSet::new();
        let mut add = |text: &str| {
            // The last part of an ID is a name.
            private.insert(text.rsplit('/').next().unwrap_or(text).to_lowercase());
        };
        let mut creators = Vec::new();
        for list in site.lists() {
            for item in site.list(list, None).await.unwrap().items {
                add(&item.id);
                add(&item.title);
                creators.extend(item.creator);
            }
        }
        if site.has(Features::SUBSCRIPTIONS) {
            let plugin = site.with_login("1");
            creators.extend(plugin.subscriptions(None).await.unwrap().items);
            add(&plugin.account().await.unwrap().name);
        }
        for creator in creators {
            add(&creator.id);
            add(&creator.name);
        }
        private.retain(|text| text.len() > 3);

        capture::start(log::LevelFilter::Trace);
        capture::take();
        // Without `/`, a whole address would be a host, and the core names unknown hosts.
        let moods = ['=', '"', ':'].map(Mood::Without);
        let cuts = (1..10).map(|part| Mood::Cut(part * 100));
        for mood in moods.into_iter().chain(cuts).chain([Mood::Fine, Mood::Status(403)]) {
            site.set(mood);
            site.call_everything().await;
            let lines = capture::take();
            assert!(!lines.is_empty());
            for line in lines {
                let lower = line.to_lowercase();
                let found = private.iter().find(|text| lower.contains(text.as_str()));
                assert!(found.is_none(), "{mood:?}: {found:?} is in {line}");
            }
        }
        capture::start(log::LevelFilter::Off);
        site.set(Mood::Fine);
    }
}
