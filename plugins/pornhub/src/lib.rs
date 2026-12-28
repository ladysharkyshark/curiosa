//! PornHub.

mod account;
mod comment;
mod creator;
mod list;
mod send;
mod shorties;
mod video;

use std::collections::HashSet;

use curiosa_plugin::*;
use scraper::Html;

const SITE: &str = "https://www.pornhub.com";

struct PornHub;

/// What someone sets for this plugin.
#[derive(Settings)]
struct Options {
    /// Shorts leaves out Shorties that are longer.
    #[setting(name = "Longest Shorties")]
    longest_shorties: shorties::Longest,
}

impl Plugin for PornHub {
    type Settings = Options;

    fn info() -> Info {
        Info {
            id: "pornhub".into(),
            name: "PornHub".into(),
            version: 5,
            site_hosts: vec!["www.pornhub.com".into()],
            media_hosts: vec!["*.phncdn.com".into()],
            login_values: vec![],
            login_addresses: vec![],
            token_page: None,
            settings: Self::Settings::describe(),
            features: Features::RECOMMENDED
                | Features::POPULAR
                | Features::NEWEST
                | Features::SEARCH
                | Features::CREATORS
                | Features::COMMENTS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER
                | Features::ACCOUNT
                | Features::FAVOURITES
                | Features::SUBSCRIPTIONS
                | Features::NEW_VIDEOS
                | Features::REPORT_VIEW
                | Features::WATCH_HISTORY
                | Features::SET_LIKED
                | Features::SET_SUBSCRIBED
                | Features::LIBRARY_SIZE
                | Features::SHORTS,
            sorts: vec![
                Sort::Relevance,
                Sort::Newest,
                Sort::MostViewed,
                Sort::TopRated,
                Sort::Longest,
            ],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        // Every language has a subdomain of its own.
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if host != "pornhub.com" && !host.ends_with(".pornhub.com") {
            return None;
        }
        if let Some(id) = list::creator_id(&format!("/{path}")) {
            return Some(Link::Creator(id));
        }
        let id = match path.strip_prefix("shorties/") {
            Some(id) => id,
            None => path.strip_prefix("view_video.php?")?.split_once("viewkey=")?.1,
        };
        let id = id.split(['&', '#', '?']).next()?;
        // `get` is where more of them come from.
        (is_id(id) && id != "get").then(|| Link::Video(id.into()))
    }

    async fn home(section: HomeSection, cursor: Option<String>) -> Result<VideoPage> {
        let own = cursor.as_deref().and_then(|cursor| cursor.strip_prefix(OWN));
        if section == HomeSection::Recommended && logged_in() && (cursor.is_none() || own.is_some())
        {
            let page = own_recommendations(page_number(own.map(Into::into))?).await?;
            if own.is_some() || !page.items.is_empty() {
                return Ok(page);
            }
            log::debug!("no recommendations for this account, so this shows the front page");
        }
        let page = page_number(cursor)?;
        let sort = match section {
            // The front page goes on with this list too.
            HomeSection::Recommended if page == 1 => {
                let list =
                    |path| list(format!("{SITE}{path}"), "#singleFeedSection, #videoCategory");
                return both(list("/"), list("/gayporn"), page).await;
            }
            HomeSection::Recommended => "",
            // The menu calls it "Hottest". Most viewed are the same videos for years.
            HomeSection::Popular => "o=ht&",
            HomeSection::Newest => "o=cm&",
        };
        let list =
            |section| list(format!("{SITE}{section}/video?{sort}page={page}"), "#videoCategory");
        both(list(""), list("/gay"), page).await
    }

    /// What was left in December 2020, when it removed most of them. Wikipedia has the number.
    async fn library_size() -> Result<u64> {
        Ok(4_000_000)
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        let page = page_number(cursor)?;
        let query = search_query(&query, now());
        let list = |section| {
            let url = format!("{SITE}{section}/video/search?{query}&page={page}");
            list(url, "#videoSearchResult")
        };
        both(list(""), list("/gay"), page).await
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let url = video::url(&id);
        let page = page(&url).await?;
        send::remember_account(&page);
        let settings = video::settings(&page)?;
        // The MP4 files are in a list of their own. If that fails, HLS can still work.
        let files = match video::files_url(&settings) {
            Some(url) => match Request::get(url).header("Referer", SITE).send().await {
                Ok(response) => response.text(),
                Err(error) => {
                    log::warn!("no MP4 files: {error:?}");
                    String::new()
                }
            },
            None => String::new(),
        };
        video::video(id, url, &page, &settings, &files, now())
    }

    async fn creator(id: String) -> Result<Creator> {
        creator::creator(id).await
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let page = page_number(cursor)?;
        let (url, selector) = creator::videos_page(&id, page)?;
        let Some(html) = list_page(url).await? else {
            return Ok(VideoPage { items: vec![], next: None });
        };
        let html = Html::parse_document(&html);
        let (mut items, more) = list::videos(&html, selector, now())?;
        // The cards of a channel don't say whose they are, and so not that they are AI either.
        let whose = creator::marked_as_ai(&html, id);
        for item in items.iter_mut().filter(|item| item.creator.is_none()) {
            item.creator.clone_from(&whose);
        }
        Ok(VideoPage { items, next: more.then(|| (page + 1).to_string()) })
    }

    async fn account() -> Result<Account> {
        account::account().await
    }

    async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
        account::favourites(cursor).await
    }

    async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
        account::subscriptions(cursor).await
    }

    async fn new_videos(cursor: Option<String>) -> Result<VideoPage> {
        account::new_videos(page_number(cursor)?).await
    }

    async fn shorts(_: ShortsSource, cursor: Option<String>) -> Result<ShortPage> {
        shorties::shorts(cursor, Self::settings().longest_shorties).await
    }

    async fn watch_history(cursor: Option<String>) -> Result<VideoPage> {
        account::watch_history(cursor).await
    }

    async fn report_view(video: String, ticket: Option<String>) -> Result<()> {
        send::view(video, ticket).await
    }

    async fn set_liked(video: String, liked: bool) -> Result<()> {
        send::like(video, liked).await
    }

    async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
        let FollowTarget::Creator(creator) = target else { return Err(Error::Unsupported) };
        send::subscribe(creator, subscribed).await
    }

    async fn comments(video: String, _: Option<String>) -> Result<CommentPage> {
        if !is_id(&video) {
            return Err(Error::NotFound);
        }
        let page = page(&video::url(&video)).await?;
        let number = video::number_of(&page).or_changed("no number for the comments")?;
        // All of them at once, the newest first.
        let url = format!("{SITE}/comment/show?id={number}&popular=0&what=video");
        let request = Request::get(url).header("X-Requested-With", "XMLHttpRequest");
        let items = comment::comments(&request.send().await?.text(), now());
        Ok(CommentPage { items, next: None })
    }
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn page_number(cursor: Option<String>) -> Result<u32> {
    cursor.map_or(Ok(1), |cursor| cursor.parse().map_err(|_| Error::NotFound))
}

fn search_query(query: &Query, now: Timestamp) -> String {
    let mut text = format!("search={}", encode(&query.text));
    let sort = match query.sort {
        None | Some(Sort::Relevance) => None,
        Some(Sort::Newest) => Some("mr"),
        Some(Sort::MostViewed) => Some("mv"),
        Some(Sort::TopRated) => Some("tr"),
        Some(Sort::Longest) => Some("lg"),
    };
    if let Some(sort) = sort {
        text += &format!("&o={sort}");
    }
    if let Some(after) = query.uploaded_after {
        text += match now.saturating_sub(after) / (24 * 60 * 60) {
            0..=1 => "&t=t",
            2..=7 => "&t=w",
            8..=31 => "&t=m",
            32..=366 => "&t=y",
            _ => "",
        };
    }
    // The site takes minutes.
    if let Some(seconds) = query.min_duration {
        text += &format!("&min_duration={}", seconds / 60);
    }
    if let Some(seconds) = query.max_duration {
        text += &format!("&max_duration={}", seconds.div_ceil(60));
    }
    text
}

/// Before the page in a cursor for the site's own recommendations.
const OWN: &str = "own:";

/// What the site picks for someone who is logged in. Empty if they turned that off, or if the browser of
/// the login hasn't accepted all cookies.
async fn own_recommendations(page: u32) -> Result<VideoPage> {
    let list =
        |section| list(format!("{SITE}{section}/recommended?page={page}"), "#recommendedListings");
    let first = match list("").await {
        // Then the other section has none either.
        Ok((items, _)) if page == 1 && items.is_empty() => {
            return Ok(VideoPage { items: vec![], next: None });
        }
        Err(Error::SiteChanged(_)) if page == 1 => {
            return Ok(VideoPage { items: vec![], next: None });
        }
        first => first,
    };
    let mut found = both(async { first }, list("/gay"), page).await?;
    found.next = found.next.map(|page| format!("{OWN}{page}"));
    Ok(found)
}

/// The site has two sections: gay videos, and all others. We show both, in turn.
async fn both(
    first: impl Future<Output = Result<(Vec<VideoItem>, bool)>>,
    second: impl Future<Output = Result<(Vec<VideoItem>, bool)>>,
    page: u32,
) -> Result<VideoPage> {
    // Not at once, and not at all after a refusal. The site answered 403 after a few pages in a row.
    let first = first.await;
    if let Err(error @ (Error::Blocked(_) | Error::Request(RequestError::Status(403 | 429)))) =
        first
    {
        return Err(error);
    }
    let second = second.await;
    // One section is better than none.
    let ((first, more), (second, more_too)) = match (first, second) {
        (Ok(first), Ok(second)) => (first, second),
        (Ok(one), Err(error)) | (Err(error), Ok(one)) => {
            log::warn!("a section is missing: {error:?}");
            (one, (vec![], false))
        }
        (Err(error), Err(_)) => return Err(error),
    };
    // Some words, such as "gay", make the site show the other section in both.
    let mut seen = HashSet::new();
    let mut items = interleave([first, second]);
    items.retain(|item| seen.insert(item.id.clone()));
    Ok(VideoPage { items, next: (more || more_too).then(|| (page + 1).to_string()) })
}

/// Fetches a list of videos, and whether there are more.
async fn list(url: String, list: &str) -> Result<(Vec<VideoItem>, bool)> {
    match list_page(url).await? {
        Some(page) => list::videos(&Html::parse_document(&page), list, now()),
        None => Ok((vec![], false)),
    }
}

/// Fetches a page with a list, or `None` if the list is empty.
async fn list_page(url: String) -> Result<Option<String>> {
    let response = Request::get(url).send_any().await?;
    let status = response.status;
    let page = response.text();
    if let Some(block) = refused(&page) {
        return Err(Error::Blocked(block));
    }
    match status {
        200 => Ok(Some(page)),
        // Nothing found, or past the last page.
        404 => {
            log::debug!("a 404 means an empty list here");
            Ok(None)
        }
        status => Err(RequestError::Status(status).into()),
    }
}

/// Fetches a page, and recognises the ones that the site shows instead.
async fn page(url: &str) -> Result<String> {
    let response = Request::get(url).send_any().await?;
    let status = response.status;
    let page = response.text();
    // Also if it is an error, because that can come with a check.
    if let Some(block) = refused(&page) {
        return Err(Error::Blocked(block));
    }
    match status {
        200..300 => Ok(page),
        404 | 410 => Err(Error::NotFound),
        status => Err(RequestError::Status(status).into()),
    }
}

fn refused(page: &str) -> Option<Block> {
    // Computes a cookie in JavaScript, and then reloads.
    if page.contains("RNKEY") || page.contains(r#"onload="go()""#) {
        log::debug!("this is a check that needs JavaScript");
        return Some(Block::Challenge);
    }
    page.contains("sfw-page").then_some(Block::SafeForWorkOnly)
}

curiosa_plugin::export!(PornHub);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_addresses() {
        let id = |url| match PornHub::parse_url(url) {
            Some(Link::Video(id)) => Some(id),
            _ => None,
        };
        let found = Some("ph5f0c1a2b3d4e5".to_owned());
        assert_eq!(id("https://www.pornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5"), found);
        assert_eq!(
            id("https://de.pornhub.com/view_video.php?a=b&viewkey=ph5f0c1a2b3d4e5&c"),
            found
        );
        assert_eq!(id("https://www.pornhub.com/shorties/ph5f0c1a2b3d4e5"), found);
        assert_eq!(id("https://www.pornhub.com/shorties/get?token=a"), None);
        assert_eq!(id("https://notpornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5"), None);
        assert_eq!(id("https://www.pornhub.com/view_video.php?viewkey="), None);
        assert_eq!(id("https://www.pornhub.com/"), None);
    }

    #[test]
    fn asks_for_what_was_searched() {
        let query = Query {
            text: "a & b".into(),
            sort: Some(Sort::Newest),
            min_duration: Some(600),
            max_duration: Some(601),
            uploaded_after: Some(1_800_000_000 - 7 * 86_400),
            min_height: None,
            filters: vec![],
        };
        let query = search_query(&query, 1_800_000_000);
        assert_eq!(query, "search=a+%26+b&o=mr&t=w&min_duration=10&max_duration=11");
    }

    #[test]
    fn says_why_there_is_no_page() {
        assert_eq!(refused(r#"<body onload="go()">"#), Some(Block::Challenge));
        assert_eq!(refused(r#"<body class="sfw-page">"#), Some(Block::SafeForWorkOnly));
        assert_eq!(refused("<body>"), None);
    }

    #[test]
    fn asks_nothing_more_after_a_refusal() {
        use futures_util::FutureExt;

        let mut asked = false;
        let second = async {
            asked = true;
            Ok((vec![], false))
        };
        let refused = || Error::Request(RequestError::Status(403));
        let page = both(async { Err(refused()) }, second, 1).now_or_never();
        assert_eq!(page, Some(Err(refused())));
        assert!(!asked);
    }
}
