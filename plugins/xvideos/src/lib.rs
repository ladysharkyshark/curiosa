//! XVideos.

mod comment;
mod creator;
mod list;
mod video;

use std::collections::HashSet;

use curiosa_plugin::*;
use futures_util::future::join_all;
use serde_json::Value;

const SITE: &str = "https://www.xvideos.com";

/// The same site in other languages, for addresses that someone pastes. `xvideos.com` also has a
/// subdomain for each.
const OTHER_SITES: [&str; 5] =
    ["xvideos.com", "xvideos.es", "xvideos-ar.com", "xvideos-india.com", "xv-ru.com"];

/// Paths that look like the name of a channel.
const PAGES: [&str; 16] = [
    "account",
    "amateurs-index",
    "best",
    "c",
    "channels-index",
    "gay",
    "history",
    "legal",
    "new",
    "pornstars-index",
    "privacy",
    "profileslist",
    "shemale",
    "tags",
    "terms",
    "trans",
];

struct XVideos;

impl Plugin for XVideos {
    type Settings = ();

    fn info() -> Info {
        Info {
            id: "xvideos".into(),
            name: "XVideos".into(),
            version: 4,
            site_hosts: vec!["www.xvideos.com".into()],
            // Which of its servers has a video changes.
            media_hosts: vec!["*.xvideos-cdn.com".into()],
            login_values: vec![],
            login_addresses: vec![],
            token_page: None,
            settings: Self::Settings::describe(),
            features: Features::POPULAR
                | Features::NEWEST
                | Features::SEARCH
                | Features::CREATORS
                | Features::COMMENTS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER
                | Features::MIN_HEIGHT
                | Features::AI_VIDEOS
                | Features::LIBRARY_SIZE,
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
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if !OTHER_SITES.iter().any(|site| host.strip_suffix(site).is_some_and(is_subdomain)) {
            return None;
        }
        let path = format!("/{path}");
        if let Some(id) = list::video_id(&path) {
            return Some(Link::Video(id));
        }
        let first = path.split(['/', '?', '#']).nth(1)?;
        if PAGES.contains(&first) {
            return None;
        }
        list::creator_id(&path).map(Link::Creator)
    }

    async fn home(section: HomeSection, cursor: Option<String>) -> Result<VideoPage> {
        let now = now();
        sections(cursor, |section_of_site, page| match section {
            HomeSection::Popular => popular(section_of_site, page, now),
            _ => newest(section_of_site, page),
        })
        .await
    }

    /// A rough guess, because the site publishes no number.
    async fn library_size() -> Result<u64> {
        Ok(10_000_000)
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        let (words, filters) = (encode(&query.text), filters(&query, now()));
        sections(cursor, |section, page| search_url(&words, &filters, section, page)).await
    }

    async fn video(id: String) -> Result<Video> {
        let page = get(video_url(&id)?).await?;
        video::video(id, &page, now())
    }

    async fn creator(id: String) -> Result<Creator> {
        let url = creator::url(&id)?;
        let page = get(url.clone()).await?;
        creator::creator(id, url, &page)
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let page = page_number(cursor)?;
        let url = format!("{}/videos/new/{page}", creator::url(&id)?);
        let answer: Value = serde_json::from_str(&get(url).await?)?;
        let (items, more) = creator::videos(&answer, page, now())?;
        Ok(VideoPage { items, next: more.then(|| (page + 1).to_string()) })
    }

    async fn comments(video: String, cursor: Option<String>) -> Result<CommentPage> {
        comment::comments(&video, cursor.as_deref()).await
    }

    /// The site's category in its usual order, which has new videos on its first pages. By date or only
    /// from this week, many of its videos have nothing to do with AI.
    async fn ai_videos(cursor: Option<String>) -> Result<VideoPage> {
        let page = page_number(cursor)?;
        let url = format!("{SITE}/c/AI-239{}", path_page(page));
        let (mut items, more) = list::page(&get(url).await?, now())?;
        // The videos in the list don't say it themselves.
        items.iter_mut().for_each(|item| item.ai = true);
        Ok(VideoPage { items, next: more.then(|| (page + 1).to_string()) })
    }
}

/// Such as nothing, or `fr.`.
fn is_subdomain(text: &str) -> bool {
    text.is_empty()
        || text.strip_suffix('.').is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// The code in a video's address.
fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The site finds the title for the end of the address itself.
fn video_url(id: &str) -> Result<String> {
    if !is_id(id) {
        return Err(Error::NotFound);
    }
    // Old videos only have a number.
    let dot = if id.bytes().all(|byte| byte.is_ascii_digit()) { "" } else { "." };
    Ok(format!("{SITE}/video{dot}{id}/_"))
}

async fn get(url: String) -> Result<String> {
    Ok(Request::get(url).send().await?.text())
}

/// The site counts pages from 0.
fn page_number(cursor: Option<String>) -> Result<u32> {
    let page = cursor.map_or(Ok(0), |cursor| cursor.parse().map_err(|_| Error::NotFound))?;
    // So that there is always a next one.
    if page < u32::MAX { Ok(page) } else { Err(Error::NotFound) }
}

/// The end of an address whose first page has no number.
fn path_page(page: u32) -> String {
    if page == 0 { String::new() } else { format!("/{page}") }
}

/// A section of the site. Each address only has the videos of one, so we ask for all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    Straight,
    Gay,
    Trans,
}

const SECTIONS: [Section; 3] = [Section::Straight, Section::Gay, Section::Trans];

fn newest(section: Section, page: u32) -> String {
    let path = match (section, page) {
        (Section::Straight, 0) => "/",
        (Section::Straight, _) => "/new",
        (Section::Gay, _) => "/gay",
        (Section::Trans, _) => "/trans",
    };
    format!("{SITE}{path}{}", path_page(page))
}

/// The site only has a list of the best videos for the straight section, one for each month. For the
/// others, this searches for what most people watched this week. It needs a word.
fn popular(section: Section, page: u32, now: Timestamp) -> String {
    let words = match section {
        // This leads to the last month that is over.
        Section::Straight if page == 0 => return format!("{SITE}/best"),
        Section::Straight => {
            let (year, month) = last_month(now);
            return format!("{SITE}/best/{year}-{month:02}/{page}");
        }
        Section::Gay => "gay",
        Section::Trans => "trans",
    };
    search_url(words, "&sort=views&datef=week", section, page)
}

fn last_month(now: Timestamp) -> (u64, u64) {
    // Years that start in March have the leap day at their end.
    let days = now / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (year, month) =
        if month < 10 { (era * 400 + year, month + 3) } else { (era * 400 + year + 1, month - 9) };
    if month == 1 { (year - 1, 12) } else { (year, month - 1) }
}

fn search_url(words: &str, filters: &str, section: Section, page: u32) -> String {
    let section = match section {
        Section::Straight => "",
        Section::Gay => "&typef=gay",
        Section::Trans => "&typef=shemale",
    };
    let page = if page == 0 { String::new() } else { format!("&p={page}") };
    format!("{SITE}/?k={words}{filters}{section}{page}")
}

/// The part of a search address for everything but the words, the section and the page.
fn filters(query: &Query, now: Timestamp) -> String {
    let mut filters = String::new();
    filters += match query.sort {
        None | Some(Sort::Relevance) => "",
        Some(Sort::Newest) => "&sort=uploaddate",
        Some(Sort::MostViewed) => "&sort=views",
        Some(Sort::TopRated) => "&sort=rating",
        Some(Sort::Longest) => "&sort=length",
    };
    filters += match query.uploaded_after.map(|after| now.saturating_sub(after) / 86_400) {
        // Three days are the shortest.
        Some(..=3) => "&datef=today",
        Some(..=7) => "&datef=week",
        Some(..=31) => "&datef=month",
        Some(..=93) => "&datef=3month",
        // Too short for a year, but without it, the site would show much older ones.
        Some(..=366) => "&datef=6month",
        _ => "",
    };
    // The app removes what is too short or too long, so a step can have more than someone wants.
    filters += match (query.min_duration.unwrap_or(0), query.max_duration.unwrap_or(u32::MAX)) {
        (1200.., _) => "&durf=20min_more",
        (600.., ..=1200) => "&durf=10-20min",
        (600.., _) => "&durf=10min_more",
        (_, ..=180) => "&durf=1-3min",
        // Without those below 3 minutes, because the site can't search for both.
        (_, ..=600) => "&durf=3-10min",
        _ => "",
    };
    filters += match query.min_height {
        None => "",
        Some(..=720) => "&quality=hd",
        // The site has nothing above it.
        Some(_) => "&quality=1080P",
    };
    filters
}

/// The page, and the sections that still have one. As a cursor, such as `2:0,2`.
fn read_cursor(cursor: Option<&str>) -> Option<(u32, Vec<usize>)> {
    let Some(cursor) = cursor else { return Some((0, (0..SECTIONS.len()).collect())) };
    let (page, sections) = cursor.split_once(':')?;
    let sections = sections.split(',').map(|section| section.parse().ok());
    let sections: Vec<usize> = sections.collect::<Option<_>>()?;
    let page = page.parse().ok().filter(|page| *page < u32::MAX)?;
    sections.iter().all(|section| *section < SECTIONS.len()).then_some((page, sections))
}

/// Gets the same page from several sections, and shows them in turn. `url` makes the address.
async fn sections(
    cursor: Option<String>,
    url: impl Fn(Section, u32) -> String,
) -> Result<VideoPage> {
    let (page, sections) = read_cursor(cursor.as_deref()).ok_or(Error::NotFound)?;
    let now = now();
    let pages = sections.iter().map(|section| {
        let url = url(SECTIONS[*section], page);
        async move { list::page(&get(url).await?, now) }
    });
    let (mut lists, mut more, mut failed) = (Vec::new(), Vec::new(), None);
    for (section, page) in sections.iter().zip(join_all(pages).await) {
        match page {
            Ok((items, has_more)) => {
                lists.push(items);
                if has_more {
                    more.push(section.to_string());
                }
            }
            Err(error) => {
                log::warn!("the section {:?} is missing: {error:?}", SECTIONS[*section]);
                // It can work again for the next page.
                more.push(section.to_string());
                failed.get_or_insert(error);
            }
        }
    }
    // Some sections are better than none.
    if let (true, Some(error)) = (lists.is_empty(), failed) {
        return Err(error);
    }
    let mut seen = HashSet::new();
    let mut items = interleave(lists);
    items.retain(|item| seen.insert(item.id.clone()));
    let next = (!more.is_empty()).then(|| format!("{}:{}", page + 1, more.join(",")));
    Ok(VideoPage { items, next })
}

curiosa_plugin::export!(XVideos);

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = 1_800_000_000;

    #[test]
    fn recognises_addresses() {
        let link = |path: &str| XVideos::parse_url(&format!("https://{path}"));
        let video = |id: &str| Some(Link::Video(id.into()));
        assert_eq!(link("www.xvideos.com/video.oab1/a_title?x"), video("oab1"));
        assert_eq!(link("xvideos.com/video.oab1"), video("oab1"));
        assert_eq!(link("fr.xvideos.com/video123/a_title"), video("123"));
        assert_eq!(link("www.xvideos.es/video.oab1/12/0/a_title"), video("oab1"));
        assert_eq!(link("www.notxvideos.com/video.oab1/a"), None);
        let creator = |id: &str| Some(Link::Creator(id.into()));
        assert_eq!(link("www.xvideos.com/some_one"), creator("channels/some_one"));
        assert_eq!(link("www.xvideos.com/profiles/some-one#a"), creator("profiles/some-one"));
        for page in ["", "gay", "best/2026-11", "?k=a", "c/AI-239", "tags/a", "gay?a"] {
            assert_eq!(link(&format!("www.xvideos.com/{page}")), None, "{page}");
        }
    }

    #[test]
    fn makes_addresses_of_videos() {
        assert_eq!(video_url("oab1").unwrap(), "https://www.xvideos.com/video.oab1/_");
        assert_eq!(video_url("123").unwrap(), "https://www.xvideos.com/video123/_");
        assert_eq!(video_url("a/b"), Err(Error::NotFound));
    }

    #[test]
    fn asks_every_section() {
        let urls = SECTIONS.map(|section| newest(section, 0).replace(SITE, ""));
        assert_eq!(urls, ["/", "/gay", "/trans"]);
        let urls = SECTIONS.map(|section| newest(section, 2).replace(SITE, ""));
        assert_eq!(urls, ["/new/2", "/gay/2", "/trans/2"]);
        let urls = SECTIONS.map(|section| popular(section, 1, NOW).replace(SITE, ""));
        assert_eq!(
            urls,
            [
                "/best/2026-12/1",
                "/?k=gay&sort=views&datef=week&typef=gay&p=1",
                "/?k=trans&sort=views&datef=week&typef=shemale&p=1"
            ]
        );
    }

    #[test]
    fn knows_the_last_month() {
        // 2027-01-15, 2024-02-29, 2024-03-01 and 2026-12-31.
        let dates = [NOW, 1_709_164_800, 1_709_251_200, 1_798_675_200];
        assert_eq!(dates.map(last_month), [(2026, 12), (2024, 1), (2024, 2), (2026, 11)]);
    }

    #[test]
    fn asks_for_what_was_searched() {
        let query = |min_duration, max_duration, days: u64, min_height| Query {
            text: String::new(),
            sort: Some(Sort::Newest),
            min_duration,
            max_duration,
            uploaded_after: Some(NOW - days * 86_400),
            min_height,
            filters: vec![],
        };
        let short = filters(&query(None, Some(600), 1, Some(720)), NOW);
        assert_eq!(short, "&sort=uploaddate&datef=today&durf=3-10min&quality=hd");
        let medium = filters(&query(Some(600), Some(2400), 30, None), NOW);
        assert_eq!(medium, "&sort=uploaddate&datef=month&durf=10min_more");
        let long = filters(&query(Some(2400), None, 365, Some(2160)), NOW);
        assert_eq!(long, "&sort=uploaddate&datef=6month&durf=20min_more&quality=1080P");
    }

    #[test]
    fn remembers_which_sections_have_more() {
        assert_eq!(read_cursor(None), Some((0, vec![0, 1, 2])));
        assert_eq!(read_cursor(Some("3:0,2")), Some((3, vec![0, 2])));
        for broken in ["", "3", "3:", "3:9", "x:1", "4294967295:0"] {
            assert_eq!(read_cursor(Some(broken)), None, "{broken}");
        }
    }
}
