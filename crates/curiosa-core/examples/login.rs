//! Tries what the plugins do with someone's login, on the real sites.
//!
//! ```sh
//! cargo run -p curiosa-core --example login -- FOLDER_WITH_PLUGINS SITE [seconds] [loads] [home|round|send]
//! ```
//!
//! It waits that many seconds between two loads, 5 unless told otherwise, and stops after so many of
//! them, 40 unless told otherwise. It also stops for good when the site refuses one.
//!
//! With `home`, it only tries the lists of the first page, up to two pages each, and the watch history.
//!
//! Without that, it also opens one video, and asks for the start of its streams. The site can put that
//! into the history of the account.
//!
//! With `round`, it copies who someone follows and looks once for the new videos of all of them, like the
//! app. That can take hours. If there aren't enough loads, it stops as after a refusal.
//!
//! With `send`, it changes the account: it opens a video from the first page or a short, reports a view,
//! likes it, follows its uploader and a niche, and takes the last three back. Only do that if the owner of the account says so.
//! It can't take back everything if the site refuses something: see "Telling it what someone does" in
//! `docs/sites.md`.
//!
//! `RUST_LOG=curiosa=debug` shows more.
//!
//! It copies the login of the first browser that has one for the site, and only reads without `send`. The copy is
//! gone when it ends. It prints no names, titles, addresses or numbers, only what works.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Debug;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::time::{Duration, Instant};

use curiosa_core::types::{
    CreatorItem, Features, Header, HomeSection, Method, RequestError, VideoPage,
};
use curiosa_core::{
    Answer, Browser, Cookies, Core, Fetch, Library, LibraryError, PageRequest, Playback, Plugin,
    Request, Response, Runtime, Search, SiteCreator, SiteNiche, Source, What, installed_browsers,
};
use futures_util::StreamExt;
use tokio::sync::Mutex;

mod shared;
use shared::start;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// How many pages of a list to look at.
const MAX_PAGES: usize = 10;

/// The answer to a request, for asking the plugin again without asking the site again.
#[derive(Clone)]
struct Saved {
    status: u16,
    headers: Vec<Header>,
    body: Vec<u8>,
}

/// Loads one page at a time, slowly. A plugin can ask for several pages in one call, and would not
/// wait long enough. So the ones that come too soon fail, and the call has to be repeated.
struct Slow {
    browser: Browser,
    pause: Duration,
    left: AtomicU32,
    last: Mutex<Option<Instant>>,
    saved: Mutex<HashMap<(String, bool), Saved>>,
    /// The answer with a token, for sites that turn a login into one.
    token: Mutex<Option<Saved>>,
    too_soon: AtomicBool,
    /// Whether a request that comes too soon waits instead.
    waits: AtomicBool,
    refused: AtomicBool,
}

impl Slow {
    /// Asks for a token at most once, and without a pause after it. Logging in starts over with a new copy
    /// of the browser's login each time, so it would never get to the request after the token.
    async fn token(&self, request: Request) -> Result<Response, RequestError> {
        let mut token = self.token.lock().await;
        let saved = match &*token {
            Some(saved) => saved.clone(),
            None => {
                if self.refused.load(Relaxed) {
                    return Err(RequestError::Network("stopped".into()));
                }
                let Response { status, headers, body, .. } = self.browser.fetch(request).await?;
                println!("  (asked for a token: {status})");
                if status >= 400 {
                    self.refused.store(true, Relaxed);
                }
                let saved = Saved { status, headers, body: body.read(16 << 20).await? };
                token.insert(saved).clone()
            }
        };
        let Saved { status, headers, body } = saved;
        Ok(Response { status, headers, body: body.into(), ..Response::default() })
    }

    async fn load(&self, request: Request) -> Result<Response, RequestError> {
        if request.method == Method::Post && request.url.path().ends_with("/oauth2/token") {
            return self.token(request).await;
        }
        let logged_in = !request.cookies.header(&request.url).is_empty();
        let key = (request.url.to_string(), logged_in);
        let sends = request.method != Method::Get;
        let mut last = self.last.lock().await;
        let saved = self.saved.lock().await.get(&key).cloned();
        let answer = match saved {
            Some(saved) => saved,
            None => {
                if self.refused.load(Relaxed) {
                    return Err(RequestError::Network("stopped".into()));
                }
                let left = last.map(|last| self.pause.saturating_sub(last.elapsed()));
                let left = left.unwrap_or_default();
                if self.waits.load(Relaxed) {
                    tokio::time::sleep(left).await;
                } else if !left.is_zero() {
                    self.too_soon.store(true, Relaxed);
                    return Err(RequestError::Network("too soon".into()));
                }
                if self.left.try_update(Relaxed, Relaxed, |left| left.checked_sub(1)).is_err() {
                    self.refused.store(true, Relaxed);
                    return Err(RequestError::Network("no loads left".into()));
                }
                *last = Some(Instant::now());
                let Response { status, headers, body, .. } = self.browser.fetch(request).await?;
                let what = if sends { "sent something" } else { "loaded a page" };
                println!("  ({what}: {status})");
                // Creators and videos can be gone.
                if status >= 400 && status != 404 {
                    self.refused.store(true, Relaxed);
                }
                let saved = Saved { status, headers, body: body.read(16 << 20).await? };
                let mut all = self.saved.lock().await;
                if sends {
                    // Pages can be different after it.
                    all.clear();
                } else {
                    all.insert(key, saved.clone());
                }
                saved
            }
        };
        let Saved { status, headers, body } = answer;
        Ok(Response { status, headers, body: body.into(), ..Response::default() })
    }

    /// Repeats a call until all of its pages are there.
    async fn call<T, F: Future<Output = T>>(&self, call: impl Fn() -> F) -> T {
        loop {
            self.too_soon.store(false, Relaxed);
            let result = call().await;
            if !self.too_soon.load(Relaxed) || self.refused.load(Relaxed) {
                return result;
            }
            tokio::time::sleep(self.pause).await;
        }
    }

    /// Ends everything at an error.
    async fn step<T, E: Debug, F: Future<Output = Result<T, E>>>(
        &self,
        name: &str,
        call: impl Fn() -> F,
        describe: impl Fn(&T) -> String,
    ) -> Result<T> {
        match self.call(call).await {
            Ok(value) => {
                println!("{name}: {}", describe(&value));
                Ok(value)
            }
            Err(error) => Err(format!("{name}: FAILED, {error:?}").into()),
        }
    }
}

impl Fetch for Slow {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(self.load(request))
    }
}

/// How many of the rows have something, without saying how many rows there are.
fn part<T>(items: &[T], has: impl Fn(&T) -> bool) -> &'static str {
    match items.iter().filter(|item| has(item)).count() {
        0 => "none",
        count if count == items.len() => "all",
        _ => "some",
    }
}

fn videos(page: &VideoPage) -> String {
    let items = &page.items;
    if items.is_empty() {
        return format!("empty, more: {}", page.next.is_some());
    }
    format!(
        "videos, with pictures: {}, lengths: {}, creators: {}, watched: {}, more: {}",
        part(items, |item| item.thumbnail.is_some()),
        part(items, |item| item.duration.is_some()),
        part(items, |item| item.creator.is_some()),
        part(items, |item| item.watched.is_some()),
        page.next.is_some()
    )
}

/// Loads the first pages of a list, and says whether they have the same videos.
async fn pages_of(
    core: &Core,
    id: &str,
    slow: &Slow,
    name: &str,
    what: &What,
    pages: usize,
) -> Result<()> {
    let request = core.feed(what.clone()).more().into_iter().find(|r| r.site == *id);
    // Not every site has every list.
    let Some(mut request) = request else { return Ok(()) };
    let mut seen = HashSet::new();
    for page in 1..=pages {
        // An address can do something each time, such as switching the section of the account.
        slow.saved.lock().await.clear();
        let name = format!("{name}, page {page}");
        let call = || {
            // It would keep the answer without the pages that came too soon.
            core.ask_again(what);
            core.page(what, request.clone())
        };
        let found = slow.step(&name, call, videos).await?;
        let known = part(&found.items, |item| seen.contains(&item.id));
        println!("  on the pages before: {known}");
        seen.extend(found.items.into_iter().map(|item| item.id));
        request.cursor = found.next;
        if request.cursor.is_none() {
            break;
        }
    }
    Ok(())
}

async fn home(core: &Core, id: &str, slow: &Slow) -> Result<()> {
    use HomeSection::{Newest, Popular, Recommended};
    // The popular ones have pages like the newest.
    for (section, pages) in [(Recommended, 2), (Popular, 1), (Newest, 2)] {
        let name = format!("{section:?}");
        pages_of(core, id, slow, &name, &What::Home(section), pages).await?;
    }
    let site = core.site(id).ok_or("no such plugin")?;
    if site.info().features.contains(Features::WATCH_HISTORY) {
        slow.step("watch history", || core.watch_history(id, None), videos).await?;
    }
    Ok(())
}

/// Copies who someone follows, and looks for new videos once, like the app. That takes as long as in the
/// app: a minute for each creator, if the site has a list of the new videos of everyone.
async fn round(core: &Core, id: &str, slow: &Slow) -> Result<()> {
    // The app waits by itself, and doesn't repeat what came too soon.
    slow.waits.store(true, Relaxed);
    let copied = core.copy_subscriptions(id).await?;
    println!("copied: some: {}, missing: {:?}", copied.new > 0, copied.missing);
    if let Some(error) = copied.stopped {
        return Err(format!("copying stopped: {error:?}").into());
    }
    let mut checks = core.check_subscriptions(Duration::ZERO)?;
    let mut failed = false;
    while let Some(checked) = checks.next().await {
        let found = checked.result.as_ref().map(|new| if *new > 0 { "some" } else { "nothing" });
        println!("{}: {found:?}", checked.what.name());
        failed |= checked.result.is_err();
    }
    let refused = core.library().break_until(id)?.is_some();
    println!("the round is over, with a failure: {failed}, with a refusal: {refused}");
    if refused { Err("refused".into()) } else { Ok(()) }
}

/// Whether a video is in the site's own history, if the plugin can read that.
async fn in_history(core: &Core, id: &str, slow: &Slow, video: &str) -> Result<()> {
    if core.site(id).is_some_and(|site| site.info().features.contains(Features::WATCH_HISTORY)) {
        slow.saved.lock().await.clear();
        let call = || core.watch_history(id, None);
        slow.step("watch history", call, |page| {
            let place = page.items.iter().position(|item| item.id == video);
            format!("has the video: {}, as the first: {}", place.is_some(), place == Some(0))
        })
        .await?;
    }
    Ok(())
}

/// Tells the site things, and takes back what can be taken back, also after an error.
async fn send(core: &Core, id: &str, slow: &Slow, plugin: &Plugin) -> Result<()> {
    core.library().change_settings(|settings| {
        settings.send_watched = vec![id.into()];
        settings.send_likes = vec![id.into()];
        settings.send_subscriptions = vec![id.into()];
    })?;
    let first = |what: &What| core.feed(what.clone()).more().into_iter().find(|r| r.site == *id);
    let lists = [What::Home(HomeSection::Popular), What::Shorts];
    let found = lists.into_iter().find_map(|what| first(&what).map(|request| (what, request)));
    let (what, request) = found.ok_or("no list")?;
    let call = || {
        core.ask_again(&what);
        core.page(&what, request.clone())
    };
    let found = slow.step("a list", call, videos).await?;
    let known = found.items.iter().find(|item| item.creator.is_some());
    let video = known.or(found.items.first()).ok_or("no video")?.id.clone();
    in_history(core, id, slow, &video).await?;

    let open = async |name: &str| {
        slow.saved.lock().await.clear();
        let call = || core.video(id, video.clone());
        slow.step(name, call, |video| format!("liked: {:?}", video.liked)).await
    };
    let opened = open("a video").await?;
    in_history(core, id, slow, &video).await?;

    // As an app's player does.
    let mut playback = Playback::new(core, id, &video);
    playback.play(Source::Stream(0));
    playback.works();
    for second in 0..12 {
        playback.at(Duration::from_secs(second), Some(Duration::from_secs(600)), false);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    drop(playback);
    println!("played it for 11 seconds. The log says if that was a view");
    tokio::time::sleep(slow.pause).await;
    in_history(core, id, slow, &video).await?;

    // Each is tried, even if the one before it failed.
    let mut results = vec![];
    if core.sends_likes(id) && opened.liked == Some(false) {
        let set = async |liked: bool| {
            let name = if liked { "a like" } else { "taking it back" };
            slow.step(name, || core.set_liked(id, &video, liked), |()| "sent".into()).await
        };
        results.push(set(true).await);
        results.push(open("the video after it").await.map(drop));
        results.push(set(false).await);
        results.push(open("the video at the end").await.map(drop));
    }
    if core.sends_subscriptions(id) {
        if let Some(creator) = opened.item.creator {
            results.push(follow_creator(core, id, slow, creator).await);
        }
        if core.site(id).is_some_and(|site| site.info().features.contains(Features::NICHES)) {
            results.push(follow_niche(core, id, slow, plugin).await);
        }
    }
    for error in results.iter().filter_map(|result| result.as_ref().err()) {
        println!("{error}");
    }
    if results.iter().any(Result::is_err) { Err("not everything worked".into()) } else { Ok(()) }
}

async fn follow_creator(core: &Core, id: &str, slow: &Slow, creator: CreatorItem) -> Result<()> {
    let mut cursor = None;
    for number in 1..=MAX_PAGES {
        let call = || core.site_subscriptions(id, cursor.clone());
        let name = format!("subscriptions, page {number}");
        let page = slow.step(&name, call, |page| format!("more: {}", page.next.is_some())).await?;
        if page.items.iter().any(|item| item.id == creator.id) {
            println!("they follow this one already, so nothing is sent");
            return Ok(());
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    if cursor.is_some() {
        println!("there are too many subscriptions to know them all, so nothing is sent");
        return Ok(());
    }
    let creator = SiteCreator { site: id.into(), item: creator };
    follow_twice(slow, "a subscription", |follow| core.subscribe(&creator, follow)).await
}

/// The plugin with the login of a browser, for calls that the core only makes by itself.
async fn logged_in(core: &Core, id: &str, plugin: &Plugin) -> Result<Plugin> {
    let addresses = core.login_addresses(id);
    for browser in installed_browsers() {
        for profile in browser.profiles() {
            let cookies = browser.cookies(profile, &addresses).await.unwrap_or_default();
            if !cookies.is_empty() {
                return Ok(plugin.logged_in(Cookies::of(&cookies, browser.engine())));
            }
        }
    }
    Err("no login".into())
}

async fn follow_niche(core: &Core, id: &str, slow: &Slow, plugin: &Plugin) -> Result<()> {
    let site = logged_in(core, id, plugin).await?;
    let (mut cursor, mut followed) = (None, HashSet::new());
    for number in 1..=MAX_PAGES {
        let name = format!("followed niches, page {number}");
        let call = || site.followed_niches(cursor.clone());
        let page = slow.step(&name, call, |page| format!("more: {}", page.next.is_some())).await?;
        let new = page.items.iter().filter(|niche| followed.insert(niche.id.clone())).count();
        if new < page.items.len() {
            println!("  some of these were there before");
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    if cursor.is_some() {
        println!("there are too many niches to know them all, so nothing is sent");
        return Ok(());
    }
    let first = PageRequest { site: id.into(), cursor: None };
    let call = || core.niches(None, first.clone());
    let all = slow.step("niches", call, |page| format!("more: {}", page.next.is_some())).await?;
    let Some(item) = all.items.into_iter().find(|niche| !followed.contains(&niche.id)) else {
        println!("they follow all of these already, so nothing is sent");
        return Ok(());
    };
    let niche = SiteNiche { site: id.into(), item };
    follow_twice(slow, "a niche", |follow| core.follow_niche(&niche, follow)).await
}

/// Follows something and takes it back, each twice. The second time, most plugins see that the site knows
/// it already, and send nothing.
async fn follow_twice(
    slow: &Slow,
    name: &str,
    tell: impl Fn(bool) -> Result<Answer<'static, ()>, LibraryError>,
) -> Result<()> {
    let set = async |follow: bool| {
        let name = if follow { name } else { "taking it back" };
        let call = || {
            let answer = tell(follow);
            async { answer.map_err(|error| error.to_string())?.await.map_err(|e| format!("{e:?}")) }
        };
        slow.step(name, call, |()| "done".into()).await
    };
    let followed = set(true).await;
    println!("once more:");
    let again = set(true).await;
    set(false).await?;
    println!("once more:");
    set(false).await?;
    followed.and(again)
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::init();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [folder, id, more @ ..] = &*args else { return Err("which folder and site?".into()) };
    let number = |index: usize, other| more.get(index).map_or(Ok(other), |text| text.parse());
    let slow = Arc::new(Slow {
        browser: Browser::new()?,
        pause: Duration::from_secs(number(0, 5)?.into()),
        left: number(1, 40)?.into(),
        last: Mutex::default(),
        saved: Mutex::default(),
        token: Mutex::default(),
        too_soon: false.into(),
        waits: false.into(),
        refused: false.into(),
    });
    let wasm = std::fs::read(Path::new(folder).join(format!("{id}.wasm")))?;
    let plugin = Runtime::new()?.load(wasm, slow.clone()).await?;
    let core = Core::with_sites(vec![Arc::new(plugin.clone())], Library::in_memory()?);
    let site = core.site(id).ok_or("no such plugin")?;
    let has = |feature| site.info().features.contains(feature);

    match slow.call(|| site.account()).await {
        Ok(_) => println!("without a login: WRONG, it says that someone is logged in"),
        Err(error) => println!("without a login: {error:?}"),
    }
    for browser in installed_browsers() {
        match slow.call(|| core.log_in_from(id, &browser)).await {
            Ok(account) => {
                println!("{}: logged in, with a name: {}", browser.name, !account.name.is_empty());
                break;
            }
            Err(error) => println!("{}: {error:?}", browser.name),
        }
    }
    if !core.is_logged_in(id) {
        return Err("no login".into());
    }
    if more.get(2).is_some_and(|what| what == "home") {
        return home(&core, id, &slow).await;
    }
    if more.get(2).is_some_and(|what| what == "round") {
        return round(&core, id, &slow).await;
    }
    if more.get(2).is_some_and(|what| what == "send") {
        return send(&core, id, &slow, &plugin).await;
    }
    // First, because PornHub refused creators while other pages still worked.
    if has(Features::NEW_VIDEOS) {
        let new = slow.step("new_videos", || core.new_videos(id, None), videos).await?;
        if let Some(CreatorItem { id: creator, name, .. }) =
            new.items.into_iter().find_map(|item| item.creator)
        {
            let what = What::Creator { site: id.into(), id: creator, name };
            pages_of(&core, id, &slow, "a creator in it", &what, 2).await?;
        }
    }

    let mut favourite = None;
    if has(Features::FAVOURITES) {
        let (mut cursor, mut seen) = (None, HashSet::new());
        for page in 1..=MAX_PAGES {
            let login = What::Favourites;
            let mut feed = core.feed(login.clone());
            let mut request = feed.more().into_iter().find(|r| r.site == *id).ok_or("no feed")?;
            request.cursor = cursor;
            let name = format!("favourites, page {page}");
            let found = slow.step(&name, || core.page(&login, request.clone()), videos).await?;
            let new = found.items.iter().filter(|item| seen.insert(item.id.clone())).count();
            if new < found.items.len() {
                println!("  some of these were there before");
            }
            favourite = favourite.or_else(|| found.items.first().map(|item| item.id.clone()));
            cursor = found.next;
            if cursor.is_none() {
                break;
            }
        }
    }
    if has(Features::SUBSCRIPTIONS) {
        let (mut cursor, mut seen) = (None, HashSet::new());
        for page in 1..=MAX_PAGES {
            let name = format!("subscriptions, page {page}");
            let call = || core.site_subscriptions(id, cursor.clone());
            let found = slow.step(&name, call, |page| {
                let (items, more) = (&page.items, page.next.is_some());
                if items.is_empty() {
                    return format!("empty, more: {more}");
                }
                let avatars = part(items, |item| item.avatar.is_some());
                // The first part of an ID is the kind, such as a model or a channel.
                let kinds: BTreeSet<_> =
                    items.iter().filter_map(|item| item.id.split('/').next()).collect();
                format!(
                    "{kinds:?}, with pictures: {avatars}, more: {more}, missing: {:?}",
                    page.missing
                )
            });
            let found = found.await?;
            let new = found.items.iter().filter(|item| seen.insert(item.id.clone())).count();
            if new < found.items.len() {
                println!("  some of these were there before");
            }
            cursor = found.next;
            if cursor.is_none() {
                break;
            }
        }
    }
    // The only video that this opens, because it can be in the account's history then.
    if let Some(video) = favourite {
        let call = || core.video(id, video.clone());
        let video = slow
            .step("a favourite", call, |video| match &video.media {
                Ok(media) => format!("{} streams", media.streams.len()),
                Err(error) => format!("no streams, {error:?}"),
            })
            .await?;
        for (index, stream) in video.media.iter().flat_map(|media| &media.streams).enumerate() {
            println!("  stream {index}, {:?}: {:?}", stream.protocol, start(stream).await);
        }
    }
    let search = Search { words: "massage".into(), ..Search::default() };
    // The other lists of the first page don't need the login. `home` has them.
    for (name, what, pages) in [
        ("recommended", What::Home(HomeSection::Recommended), 2),
        ("search", What::Search(search), 1),
    ] {
        pages_of(&core, id, &slow, name, &what, pages).await?;
    }
    Ok(())
}
