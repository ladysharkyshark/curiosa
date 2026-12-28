//! Tries every function of the plugins on the real sites, and prints what works.
//!
//! ```sh
//! cargo run -p curiosa-core --example check -- FOLDER_WITH_PLUGINS [search terms]
//! ```
//!
//! With `--shorts` instead of search terms, it only tries what the page with shorts needs.
//!
//! With it, there are also 5 seconds between the requests of a plugin, and it is over for a site that
//! refuses one.
//!
//! It waits a few seconds before each step, because sites refuse someone who asks for much at once.
//!
//! It prints no titles, names or addresses, so the output can be shared.

use std::fmt::Debug;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use curiosa_core::types::{
    CommentPage, Features, HomeSection, Niche, NichePage, Protocol, Query, RequestError, ShortPage,
    ShortsSource, Sort, Stream, VideoPage,
};
use curiosa_core::{Browser, Core, Fetch, Library, Request, Response, Setup, Site};
use futures_util::StreamExt;
use tokio::sync::Mutex;

const PAUSE: Duration = Duration::from_secs(5);

/// Sends one request at a time, with a pause before the next, and nothing after a refusal.
struct Slow {
    browser: Browser,
    last: Mutex<Option<Instant>>,
    refused: AtomicBool,
}

impl Fetch for Slow {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            let mut last = self.last.lock().await;
            if let Some(last) = *last {
                tokio::time::sleep(PAUSE.saturating_sub(last.elapsed())).await;
            }
            if self.refused.load(Ordering::SeqCst) {
                return Err(RequestError::Network("not sent after a refusal".into()));
            }
            let result = self.browser.fetch(request).await;
            *last = Some(Instant::now());
            let status = result.as_ref().map(|answer| answer.status);
            println!("    a request: {:?}", status.as_ref().ok());
            if status.is_ok_and(|status| status >= 400) {
                self.refused.store(true, Ordering::SeqCst);
            }
            result
        })
    }
}

async fn step<T, E: Debug>(
    name: &str,
    call: impl Future<Output = Result<T, E>>,
    describe: impl Fn(&T) -> String,
) -> Option<T> {
    tokio::time::sleep(PAUSE).await;
    let start = Instant::now();
    let result = call.await;
    let time = start.elapsed().as_millis();
    match result {
        Ok(value) => {
            println!("  {name}: {} ({time} ms)", describe(&value));
            Some(value)
        }
        Err(error) => {
            println!("  {name}: FAILED, {error:?} ({time} ms)");
            None
        }
    }
}

/// Asks for the start of a stream the way a player would, not like a browser. Without the address,
/// because that can contain the visitor's.
async fn start(stream: &Stream) -> Result<String, String> {
    if stream.url.starts_with("data:") {
        return Ok("joined from the others".into());
    }
    let error = |error: wreq::Error| error.without_uri().to_string();
    // PornHub's servers want any user agent, and xHamster's redirect to others.
    let client = wreq::Client::builder()
        .user_agent("GStreamer souphttpsrc")
        .redirect(wreq::redirect::Policy::limited(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(error)?;
    let mut request = client.get(&stream.url).header("Range", "bytes=0-4095");
    for header in &stream.headers {
        request = request.header(&header.name, &header.value);
    }
    let response = request.send().await.map_err(error)?;
    let status = response.status();
    if !status.is_success() {
        return Err(status.to_string());
    }
    // Some servers ignore the range and send everything, so this doesn't wait for the end.
    let start = response
        .bytes_stream()
        .next()
        .await
        .unwrap_or_else(|| Ok(Default::default()))
        .map_err(error)?;
    let fine = match stream.protocol {
        Protocol::Hls => start.starts_with(b"#EXTM3U"),
        Protocol::File => start.get(4..8) == Some(b"ftyp"),
    };
    if fine { Ok(status.to_string()) } else { Err(format!("{status}, but not a video")) }
}

/// How many rows have each optional part.
fn page(page: &VideoPage) -> String {
    let items = &page.items;
    let count = |has: fn(&curiosa_core::types::VideoItem) -> bool| {
        items.iter().filter(|item| has(item)).count()
    };
    format!(
        "{} videos, {} thumbnails, {} previews, {} durations, {} views, {} dates, {} creators, more: {}",
        items.len(),
        count(|item| item.thumbnail.is_some()),
        count(|item| item.preview.is_some()),
        count(|item| item.duration.is_some()),
        count(|item| item.views.is_some()),
        count(|item| item.uploaded.is_some()),
        count(|item| item.creator.is_some()),
        page.next.is_some(),
    )
}

/// Two pages of shorts, a stream, one of them as an ordinary video, and its creator.
async fn check_shorts(site: &dyn Site) {
    let describe = |short: &ShortPage| {
        let streams = short.items.iter().filter(|short| short.media.is_some()).count();
        let next = short.next.clone();
        let items = short.items.iter().map(|short| short.item.clone()).collect();
        format!("{streams} with streams, {}", page(&VideoPage { items, next }))
    };
    let Some(first) = step("shorts", site.shorts(ShortsSource::Everything, None), describe).await
    else {
        return;
    };
    if let Some(next) = first.next {
        let Some(second) =
            step("shorts, page 2", site.shorts(ShortsSource::Everything, Some(next)), describe)
                .await
        else {
            return;
        };
        let is_old = |id: &str| first.items.iter().any(|old| old.item.id == id);
        let old = second.items.iter().filter(|new| is_old(&new.item.id)).count();
        println!("  {old} of them again");
    }
    let Some(short) = first.items.first() else { return };
    if let Some(stream) = short.media.iter().flat_map(|media| &media.streams).next() {
        let name = format!("  {:?} {:?}", stream.protocol, stream.quality);
        if step(&name, start(stream), String::clone).await.is_none() {
            return;
        }
    }
    let describe = |video: &curiosa_core::types::Video| {
        let streams = video.media.as_ref().map(|media| media.streams.len());
        format!("{streams:?} streams, {} related", video.related.len())
    };
    if step("video", site.video(short.item.id.clone()), describe).await.is_none() {
        return;
    }
    // For others, the ordinary check does it.
    if site.info().features.contains(Features::SEARCH) {
        return;
    }
    if let Some(creator) = &short.item.creator {
        step("creator, videos", site.creator_videos(creator.id.clone(), None), page).await;
    }
}

/// The niches, a search for one, its page, and two pages of its videos.
async fn check_niches(site: &dyn Site) {
    let describe = |page: &NichePage| {
        let count = |has: fn(&Niche) -> bool| page.items.iter().filter(|item| has(item)).count();
        format!(
            "{} niches, {} pictures, {} members, {} videos, more: {}",
            page.items.len(),
            count(|niche| niche.picture.is_some()),
            count(|niche| niche.members.is_some()),
            count(|niche| niche.videos.is_some()),
            page.next.is_some(),
        )
    };
    let Some(all) = step("niches", site.niches(None, None), describe).await else { return };
    let Some(first) = all.items.first() else { return };
    let word = first.name.split_whitespace().next().map(str::to_lowercase);
    if step("niches, search", site.niches(word, None), describe).await.is_none() {
        return;
    }
    let describe = |niche: &Niche| {
        format!("same name: {}, text: {}", niche.name == first.name, niche.description.is_some())
    };
    if step("niche", site.niche(first.id.clone()), describe).await.is_none() {
        return;
    }
    let describe = |shorts: &ShortPage| {
        let named = shorts.items.iter().filter(|short| !short.niches.is_empty()).count();
        format!(
            "{} shorts, {named} name niches, more: {}",
            shorts.items.len(),
            shorts.next.is_some()
        )
    };
    let source = || ShortsSource::Niche(first.id.clone());
    let shorts = step("niche, shorts", site.shorts(source(), None), describe).await;
    if let Some(next) = shorts.and_then(|page| page.next) {
        step("niche, shorts, page 2", site.shorts(source(), Some(next)), describe).await;
    }
}

async fn check(site: Arc<dyn Site>, text: &str) {
    println!("{}", site.info().name);
    if text == "--shorts" {
        if site.info().features.contains(Features::SHORTS) {
            check_shorts(&*site).await;
        }
        if site.info().features.contains(Features::NICHES) {
            check_niches(&*site).await;
        }
        return;
    }
    let query = |text: &str, sort| Query {
        text: text.into(),
        sort,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    };
    for section in [HomeSection::Recommended, HomeSection::Popular, HomeSection::Newest] {
        if !site.info().features.contains(section.feature()) {
            continue;
        }
        let home = step(&format!("{section:?}"), site.home(section, None), page).await;
        if let Some(next) = home.and_then(|page| page.next) {
            step(&format!("{section:?}, page 2"), site.home(section, Some(next)), page).await;
        }
    }
    let found = step("search", site.search(query(text, None), None), page).await;
    let next = found.as_ref().and_then(|page| page.next.clone());
    if next.is_some() {
        step("search, page 2", site.search(query(text, None), next), page).await;
    }
    let newest = query(text, Some(Sort::Newest));
    step("search, newest", site.search(newest, None), page).await;
    step("search for nonsense", site.search(query("qzxvjwkqpzy", None), None), page).await;

    let Some(found) = found else { return };
    if let Some(url) = found.items.iter().find_map(|item| item.thumbnail.as_ref()) {
        step("thumbnail", site.image(url), |image| format!("{} KB", image.len() / 1024)).await;
    }
    // The first two are from different sections.
    for item in found.items.iter().take(2) {
        let video = step("video", site.video(item.id.clone()), |video| {
            let mut text = format!(
                "{} performers, {} tags, {} related, creator: {}, media:",
                video.performers.len(),
                video.tags.len(),
                video.related.len(),
                video.item.creator.is_some(),
            );
            match &video.media {
                Ok(media) => text += &format!(" {} streams", media.streams.len()),
                Err(error) => text += &format!(" FAILED, {error:?}"),
            }
            text
        });
        let Some(video) = video.await else { continue };
        for stream in video.media.iter().flat_map(|media| &media.streams) {
            let name = format!("  {:?} {:?}", stream.protocol, stream.quality);
            step(&name, start(stream), String::clone).await;
        }
    }
    if site.info().features.contains(Features::COMMENTS) {
        let id = found.items[0].id.clone();
        let describe = |page: &CommentPage| page.items.len().to_string();
        let first = step("comments", site.comments(id.clone(), None), describe).await;
        if let Some((first, next)) = first.and_then(|page| Some((page.items, page.next?))) {
            let describe = |page: &CommentPage| {
                let old = page.items.iter().filter(|new| first.iter().any(|old| old.id == new.id));
                format!("{}, {} of them again", page.items.len(), old.count())
            };
            step("comments, page 2", site.comments(id, Some(next)), describe).await;
        }
    }
    if site.info().features.contains(Features::AI_VIDEOS) {
        step("AI videos", site.ai_videos(None), page).await;
    }
    let mut kinds: Vec<&str> = Vec::new();
    for creator in found.items.iter().filter_map(|item| item.creator.as_ref()) {
        // One of each kind, such as `model/`.
        let kind = creator.id.rsplit_once('/').map_or("", |(kind, _)| kind);
        if kinds.contains(&kind) || kinds.len() == 4 {
            continue;
        }
        kinds.push(kind);
        let id = || creator.id.clone();
        step(kind, site.creator(id()), |creator| {
            let (videos, fans) = (creator.videos, creator.subscribers);
            format!("{videos:?} videos, {fans:?} subscribers")
        })
        .await;
        step(&format!("{kind}, videos"), site.creator_videos(id(), None), page).await;
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().ok_or("which folder has the plugins?")?;
    let text = args.collect::<Vec<_>>().join(" ");
    let text = if text.is_empty() { "massage" } else { &text };
    let slow = (text == "--shorts").then_some(Slow {
        browser: Browser::new()?,
        last: Mutex::default(),
        refused: AtomicBool::new(false),
    });
    let slow = slow.map(Arc::new);
    let fetch = slow.clone().map(|slow| slow as Arc<dyn Fetch>);
    let setup = Setup { own: Some(folder.into()), fetch, ..Setup::default() };
    let core = Core::load(setup, Library::in_memory()?).await?;
    for (file, error) in core.failed() {
        println!("{}: {error}", file.display());
    }
    for site in core.sites() {
        if let Some(slow) = &slow {
            slow.refused.store(false, Ordering::SeqCst);
        }
        check(site, text).await;
    }
    Ok(())
}
