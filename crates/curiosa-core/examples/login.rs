//! Tries what the plugins do with someone's login, on the real sites.
//!
//! ```sh
//! cargo run -p curiosa-core --example login -- FOLDER_WITH_PLUGINS SITE [seconds between calls]
//! ```
//!
//! It copies the login of the first browser that has one for the site, and only reads. The copy is
//! gone when it ends. It prints no names, titles, addresses or numbers, only what works.

use std::collections::HashSet;
use std::fmt::Debug;
use std::time::Duration;

use curiosa_core::types::{Features, VideoPage};
use curiosa_core::{Core, Library, Search, What, installed_browsers};

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// How many pages of a list to look at.
const MAX_PAGES: usize = 6;

struct Steps(Duration);

impl Steps {
    /// Waits, and ends everything at an error, because the site may have had enough.
    async fn step<T, E: Debug>(
        &self,
        name: &str,
        call: impl Future<Output = Result<T, E>>,
        describe: impl Fn(&T) -> String,
    ) -> Result<T> {
        tokio::time::sleep(self.0).await;
        match call.await {
            Ok(value) => {
                println!("{name}: {}", describe(&value));
                Ok(value)
            }
            Err(error) => Err(format!("{name}: FAILED, {error:?}").into()),
        }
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
        "videos, with pictures: {}, lengths: {}, creators: {}, more: {}",
        part(items, |item| item.thumbnail.is_some()),
        part(items, |item| item.duration.is_some()),
        part(items, |item| item.creator.is_some()),
        page.next.is_some()
    )
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [folder, id, more @ ..] = &*args else { return Err("which folder and site?".into()) };
    let seconds = more.first().map_or(Ok(5), |seconds| seconds.parse())?;
    let steps = Steps(Duration::from_secs(seconds));
    let core = Core::load(&[folder], Library::in_memory()?).await?;
    for (file, error) in core.failed() {
        println!("{}: {error}", file.display());
    }
    let site = core.site(id).ok_or("no such plugin")?.clone();
    let has = |feature| site.info().features.contains(feature);

    match site.account().await {
        Ok(_) => println!("without a login: WRONG, it says that someone is logged in"),
        Err(error) => println!("without a login: {error:?}"),
    }
    for browser in installed_browsers() {
        tokio::time::sleep(steps.0).await;
        match core.log_in_from(id, &browser).await {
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

    let mut favourite = None;
    if has(Features::FAVOURITES) {
        let (mut cursor, mut seen) = (None, HashSet::new());
        for page in 1..=MAX_PAGES {
            let login = What::Favourites;
            let mut feed = core.feed(login.clone());
            let mut request = feed.more().into_iter().find(|r| r.site == *id).ok_or("no feed")?;
            request.cursor = cursor;
            let name = format!("favourites, page {page}");
            let found = steps.step(&name, core.page(&login, request), videos).await?;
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
        let mut cursor = None;
        for page in 1..=MAX_PAGES {
            let name = format!("subscriptions, page {page}");
            let call = core.site_subscriptions(id, cursor);
            let found = steps.step(&name, call, |page| {
                let (items, more) = (&page.items, page.next.is_some());
                if items.is_empty() {
                    return format!("empty, more: {more}");
                }
                let avatars = part(items, |item| item.avatar.is_some());
                format!("creators, with pictures: {avatars}, more: {more}")
            });
            cursor = found.await?.next;
            if cursor.is_none() {
                break;
            }
        }
    }
    if let Some(video) = favourite {
        steps
            .step("a favourite", core.video(id, video), |video| match &video.media {
                Ok(media) => format!("{} streams", media.streams.len()),
                Err(error) => format!("no streams, {error:?}"),
            })
            .await?;
    }
    for what in [What::Home, What::Search(Search { words: "massage".into(), ..Search::default() })]
    {
        let request = core.feed(what.clone()).more().into_iter().find(|r| r.site == *id);
        let name = if what == What::Home { "home" } else { "search" };
        steps.step(name, core.page(&what, request.ok_or("no feed")?), videos).await?;
    }
    Ok(())
}
