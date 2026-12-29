use std::collections::BTreeSet;

use curiosa_plugin::*;
use serde_json::Value;

use crate::{SITE, is_id};

pub fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(Into::into)
}

pub fn number<T: TryFrom<u64>>(value: &Value) -> Option<T> {
    value.as_u64()?.try_into().ok()
}

/// Text from simple HTML, which only has line breaks and escaped characters.
pub fn plain(html: &str) -> String {
    let mut text = String::new();
    for (index, part) in html.split('<').enumerate() {
        // Everything but the first part starts inside of a tag.
        let (tag, rest) =
            if index == 0 { ("", part) } else { part.split_once('>').unwrap_or((part, "")) };
        if tag.starts_with("br") {
            text.push('\n');
        }
        text += rest;
    }
    let escaped = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#039;", "'"), ("&amp;", "&")];
    escaped.into_iter().fold(text, |text, (from, to)| text.replace(from, to))
}

/// The videos on a page with a list, and whether another page follows.
///
/// When a search finds nothing, the site shows unrelated videos. Nothing on the page tells them from
/// results, so we show them too. `correction` and `matchedType` look like they do, but don't.
pub fn page(page: &Value) -> Result<(Vec<VideoItem>, bool)> {
    // A search, the front page or a channel, a creator, a category, and a user.
    let lists = [
        &page["searchResult"],
        &page["layoutPage"]["videoListProps"],
        &page["trendingVideoSectionComponent"]["videoListProps"],
        &page["pagesCategoryComponent"]["trendingVideoListProps"],
        &page["videoListComponent"],
    ];
    let list = lists.into_iter().map(|list| &list["videoThumbProps"]).find(|list| list.is_array());
    let list = list.ok_or_else(|| {
        log::debug!("no list of videos on a page with {}", json_shape(page));
        Error::SiteChanged("no list of videos".into())
    })?;
    let items = videos(list)?;

    let search = &page["pagination"];
    let pages = [
        &page["layoutPage"]["paginationProps"],
        &page["pagesCategoryComponent"]["paginationProps"],
        &page["paginationComponent"],
    ];
    let more = search["active"].as_u64() < search["maxPages"].as_u64()
        || pages
            .iter()
            .any(|pages| pages["currentPageNumber"].as_u64() < pages["lastPageNumber"].as_u64());
    Ok((items, more))
}

/// Adverts are in another list.
pub fn videos(list: &Value) -> Result<Vec<VideoItem>> {
    let list = list.as_array().or_changed("no list of videos")?;
    if let Some(entry) = list.iter().find(|entry| video(entry).is_none()) {
        log::debug!("such a video is at {}", address_shape(entry["pageURL"].as_str()));
    }
    read_all(list, "video", video)
}

/// How an address is built, for the log: the host, the start of the path, how many parts it has, and
/// characters that no ID has.
fn address_shape(url: Option<&str>) -> String {
    let Some(url) = url else { return "no address".into() };
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let odd: BTreeSet<char> =
        path.chars().filter(|c| !c.is_ascii_alphanumeric() && !"-_/".contains(*c)).collect();
    let mut parts = path.split('/');
    let (start, more) = (parts.next().unwrap_or_default(), parts.count());
    // A long one or one with numbers is more likely an ID.
    let known = start.len() <= 12 && start.bytes().all(|byte| byte.is_ascii_lowercase());
    format!("{host}/{} and {more} more parts, with {odd:?}", if known { start } else { "*" })
}

/// Reads the entries of a list. Some that can't be read are fine, but not all of them.
pub fn read_all<T>(
    list: &[Value],
    what: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<Vec<T>> {
    let mut items = Vec::new();
    let mut unread = Vec::new();
    for entry in list {
        match read(entry) {
            Some(item) => items.push(item),
            None => unread.push(entry),
        }
    }
    if let Some(entry) = unread.first() {
        let (count, all, shape) = (unread.len(), list.len(), json_shape(entry));
        log::debug!("can't read {count} of {all} entries, such as this {what}: {shape}");
    }
    if items.is_empty() && !list.is_empty() {
        return Err(Error::SiteChanged(format!("no {what} in the list can be read")));
    }
    Ok(items)
}

fn video(item: &Value) -> Option<VideoItem> {
    let url = item["pageURL"].as_str()?;
    // Favorites and others can be shorts. The site leads from the one address to the other.
    let (_, id) = url.split_once("/videos/").or_else(|| url.split_once("/shorts/"))?;
    let id = id.split(['?', '#']).next().filter(|id| is_id(id))?;
    Some(VideoItem {
        // Some new videos only have the larger one.
        thumbnail: text(&item["thumbURL"]).or_else(|| text(&item["imageURL"])),
        // This one is H.264, and the other AV1.
        preview: text(&item["trailerFallbackUrl"]).or_else(|| text(&item["trailerURL"])),
        duration: number(&item["duration"]),
        height: (item["isUHD"] == true).then_some(2160),
        views: item["views"].as_u64(),
        uploaded: item["created"].as_u64(),
        creator: landing(&item["landing"]),
        // Only on pages that were loaded with a login.
        watched: (item["isWatched"] == true).then_some(Watched { position: None, finished: true }),
        ..VideoItem::new(id, text(&item["title"])?)
    })
}

/// Who a video is from, in lists and on its page.
pub fn landing(landing: &Value) -> Option<CreatorItem> {
    creator(&landing["link"], &landing["name"], &landing["logo"])
}

pub fn creator(url: &Value, name: &Value, avatar: &Value) -> Option<CreatorItem> {
    Some(CreatorItem {
        id: creator_id(url.as_str()?)?,
        name: text(name)?,
        avatar: text(avatar),
        ai: false,
    })
}

/// The start of a path, such as `creators/name` or `gay/channels/name`. Users have the address
/// `users/profiles/name` too, which gives `users/name`.
pub fn creator_id(url: &str) -> Option<String> {
    let path = url.strip_prefix(SITE)?.strip_prefix('/')?.split(['?', '#']).next()?;
    let (section, path) = ["gay/", "shemale/"]
        .into_iter()
        .find_map(|section| Some((section, path.strip_prefix(section)?)))
        .unwrap_or(("", path));
    let mut parts = path.split('/');
    let (kind, mut name) = (parts.next()?, parts.next()?);
    if (kind, name) == ("users", "profiles") {
        name = parts.next()?;
    }
    let fine = ["creators", "pornstars", "channels", "users"].contains(&kind) && is_id(name);
    fine.then(|| format!("{section}{kind}/{name}"))
}

/// The part of a search address for everything but the text and the page.
pub fn filters(query: &Query, now: Timestamp) -> String {
    let mut filters = String::new();
    filters += match query.sort {
        None | Some(Sort::Relevance) => "",
        Some(Sort::Newest) => "&sort=newest",
        Some(Sort::MostViewed) => "&sort=views",
        Some(Sort::TopRated) => "&sort=best",
        Some(Sort::Longest) => "&sort=longest",
    };
    // The site takes minutes.
    if let Some(seconds) = query.min_duration {
        filters += &format!("&min-duration={}", seconds / 60);
    }
    if let Some(seconds) = query.max_duration {
        filters += &format!("&max-duration={}", seconds.div_ceil(60));
    }
    if let Some(after) = query.uploaded_after {
        filters += match now.saturating_sub(after) / (24 * 60 * 60) {
            0..=1 => "&date=latest",
            2..=7 => "&date=weekly",
            8..=31 => "&date=monthly",
            32..=366 => "&date=yearly",
            _ => "",
        };
    }
    filters += match query.min_height {
        None => "",
        Some(..=720) => "&quality=720p",
        Some(..=1080) => "&quality=1080p",
        // The site has nothing in between.
        Some(_) => "&quality=2160p",
    };
    filters
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_search_results() {
        let results = serde_json::from_str(include_str!("../tests/search.json")).unwrap();
        let (items, more) = page(&results).unwrap();
        assert!(more);
        assert_eq!(items.len(), 3);
        let first = &items[0];
        assert_eq!(first.id, "sample-video-title-1-xhAbC1d");
        assert_eq!((first.duration, first.height), (Some(1082), Some(2160)));
        assert!(first.preview.as_ref().unwrap().ends_with(".t.mp4"));
        assert_eq!(first.creator.as_ref().unwrap().id, "creators/sample-creator-1");
        assert_eq!(items[1].creator.as_ref().unwrap().id, "users/sample-user-1");
        assert_eq!(items[2].creator, None);
    }

    #[test]
    fn reads_a_category() {
        let results = serde_json::from_str(include_str!("../tests/ai.json")).unwrap();
        let (items, more) = page(&results).unwrap();
        assert!(more);
        // Not the galleries that are on the same page.
        assert_eq!(items.len(), 2);
        let results = serde_json::from_str(include_str!("../tests/ai-2.json")).unwrap();
        assert!(!page(&results).unwrap().1);
    }

    #[test]
    fn reads_shorts_among_videos() {
        let item = |url| json!({ "pageURL": url, "title": "A" });
        let list = json!([
            item("https://xhamster.com/videos/a-xh1"),
            item("https://xhamster.com/shorts/b-xh2"),
        ]);
        let ids: Vec<_> = videos(&list).unwrap().into_iter().map(|video| video.id).collect();
        assert_eq!(ids, ["a-xh1", "b-xh2"]);
    }

    #[test]
    fn shows_how_an_address_is_built() {
        let shape = |url| address_shape(Some(url));
        assert_eq!(
            shape("https://xhamster.com/videos/a-secret%20title-7?x"),
            "xhamster.com/videos and 1 more parts, with {'%'}"
        );
        assert_eq!(shape("/secret-7"), "/* and 0 more parts, with {}");
        assert_eq!(address_shape(None), "no address");
    }

    #[test]
    fn finds_who_an_address_is_about() {
        let id = |path| creator_id(&format!("{SITE}/{path}"));
        assert_eq!(id("gay/channels/a/newest").as_deref(), Some("gay/channels/a"));
        assert_eq!(id("users/a/videos").as_deref(), Some("users/a"));
        assert_eq!(id("users/profiles/a").as_deref(), Some("users/a"));
        assert_eq!(id("users/profiles/a/videos?b").as_deref(), Some("users/a"));
        assert_eq!(id("users/profiles"), None);
        assert_eq!(id("users/profiles/"), None);
    }

    #[test]
    fn finds_every_kind_of_list() {
        let list = json!({ "videoThumbProps": [] });
        let last = json!({ "currentPageNumber": 8, "lastPageNumber": 8 });
        let channel = json!({ "layoutPage": { "videoListProps": list, "paginationProps": last } });
        assert_eq!(page(&channel), Ok((vec![], false)));
        let next = json!({ "currentPageNumber": 1, "lastPageNumber": 9 });
        let creator = json!({
            "trendingVideoSectionComponent": { "videoListProps": list },
            "paginationComponent": next,
        });
        assert_eq!(page(&creator), Ok((vec![], true)));
        assert!(matches!(page(&json!({})), Err(Error::SiteChanged(_))));
        let changed = json!({ "searchResult": { "videoThumbProps": [{}] } });
        assert!(matches!(page(&changed), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn keeps_results_without_a_matching_category() {
        let mut results: Value =
            serde_json::from_str(include_str!("../tests/search.json")).unwrap();
        results["correction"] = true.into();
        results["entity"]["matchedType"] = Value::Null;
        assert_eq!(page(&results).unwrap().0.len(), 3);
        let nothing = json!({ "searchResult": { "videoThumbProps": [] } });
        assert_eq!(page(&nothing), Ok((vec![], false)));
    }

    #[test]
    fn asks_for_what_was_searched() {
        let query = Query {
            text: String::new(),
            sort: Some(Sort::TopRated),
            min_duration: Some(600),
            max_duration: Some(601),
            uploaded_after: Some(1_800_000_000 - 7 * 86_400),
            min_height: Some(1080),
            filters: vec![],
        };
        let expected = "&sort=best&min-duration=10&max-duration=11&date=weekly&quality=1080p";
        assert_eq!(filters(&query, 1_800_000_000), expected);
    }
}
