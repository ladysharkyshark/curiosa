//! xHamster.

mod account;
mod comment;
mod creator;
mod list;
mod scramble;
mod send;
mod video;

use std::collections::HashSet;

use curiosa_plugin::*;
use futures_util::future::join_all;
use serde_json::Value;

const SITE: &str = "https://xhamster.com";

struct XHamster;

impl Plugin for XHamster {
    type Settings = ();

    fn info() -> Info {
        Info {
            id: "xhamster".into(),
            name: "xHamster".into(),
            version: 7,
            site_hosts: vec!["xhamster.com".into()],
            // MP4 files redirect to the last one.
            media_hosts: ["*.xhcdn.com", "*.xhmediacdn.com", "*.ahcdn.com"].map(Into::into).into(),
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
                | Features::MIN_HEIGHT
                | Features::ACCOUNT
                | Features::FAVOURITES
                | Features::SUBSCRIPTIONS
                | Features::WATCH_HISTORY
                | Features::SET_LIKED
                | Features::SET_SUBSCRIBED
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
        // Every language has a subdomain of its own.
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if host != "xhamster.com" && !host.ends_with(".xhamster.com") {
            return None;
        }
        if let Some(id) = list::creator_id(&format!("{SITE}/{path}")) {
            return Some(Link::Creator(id));
        }
        let id = path.strip_prefix("videos/").or_else(|| path.strip_prefix("shorts/"))?;
        let id = id.split(['?', '#']).next()?;
        is_id(id).then(|| Link::Video(id.into()))
    }

    async fn home(section: HomeSection, cursor: Option<String>) -> Result<VideoPage> {
        if section == HomeSection::Recommended && logged_in() {
            return front_pages(cursor).await;
        }
        let list = match section {
            HomeSection::Recommended => "",
            HomeSection::Popular => "/best/weekly",
            HomeSection::Newest => "/newest",
        };
        sections(cursor, |section, page| {
            let page = if page == 1 { String::new() } else { format!("/{page}") };
            format!("{SITE}{section}{list}{page}")
        })
        .await
    }

    /// A rough guess, because the site publishes no number.
    async fn library_size() -> Result<u64> {
        Ok(6_000_000)
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        let filters = list::filters(&query, now());
        let text = encode(&query.text).replace('+', "%20");
        sections(cursor, |section, page| {
            format!("{SITE}{section}/search/{text}?page={page}{filters}")
        })
        .await
    }

    async fn creator(id: String) -> Result<Creator> {
        creator::creator(id).await
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let number = cursor.map_or(Ok(1), |cursor| cursor.parse().map_err(|_| Error::NotFound))?;
        let request = Request::get(creator::videos_url(&id, number)?);
        let page = read(creator::for_everyone(&id, request)).await?;
        if creator::is_private(&page) {
            return Err(Error::NotFound);
        }
        let (items, more) = list::page(&page)?;
        // Only the pages of users have this.
        let more = more || page["maxVideoPages"].as_u64() > Some(number.into());
        Ok(VideoPage { items, next: more.then(|| (number + 1).to_string()) })
    }

    async fn comments(video: String, cursor: Option<String>) -> Result<CommentPage> {
        comment::comments(&video, cursor.as_deref()).await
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

    async fn watch_history(cursor: Option<String>) -> Result<VideoPage> {
        account::watch_history(cursor).await
    }

    /// Nobody waits for this, so it asks for one section after another, and stops when one fails: the
    /// site may have had enough.
    async fn ai_videos(cursor: Option<String>) -> Result<VideoPage> {
        let (number, sections) = read_cursor(cursor.as_deref()).ok_or(Error::NotFound)?;
        let page = if number == 1 { String::new() } else { format!("/{number}") };
        let mut pages = Vec::new();
        for section in sections {
            let url = format!("{SITE}{}/categories/ai/newest{page}", SECTIONS[section]);
            let (mut items, more) = list::page(&read(Request::get(url).without_login()).await?)?;
            // The videos in this list don't say it themselves.
            items.iter_mut().for_each(|item| item.ai = true);
            pages.push((section, Ok((items, more))));
        }
        mix(number, pages)
    }

    async fn set_liked(video: String, liked: bool) -> Result<()> {
        send::like(video, liked).await
    }

    async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
        let FollowTarget::Creator(creator) = target else { return Err(Error::Unsupported) };
        send::subscribe(creator, subscribed).await
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let url = format!("{SITE}/videos/{id}");
        video::video(id, url.clone(), &page(&url).await?)
    }
}

/// The last part of a video's address, usually with the title in it.
fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

/// The site's sections: straight, gay and trans. We show them in turn. One search can cover all of
/// them, but then the straight one hides the others.
///
/// We mostly ask for them without a login. With one, the site redirects to the section that the account
/// uses, so another one would be missing. See [`front_pages`].
const SECTIONS: [&str; 3] = ["", "/gay", "/shemale"];

/// The page, and the sections that still have one. As a cursor, such as `2:0,2`.
fn read_cursor(cursor: Option<&str>) -> Option<(u32, Vec<usize>)> {
    let Some(cursor) = cursor else { return Some((1, (0..SECTIONS.len()).collect())) };
    let (page, sections) = cursor.split_once(':')?;
    let sections = sections.split(',').map(|section| section.parse().ok());
    let sections: Vec<usize> = sections.collect::<Option<_>>()?;
    let fine = sections.iter().all(|section| *section < SECTIONS.len());
    fine.then_some((page.parse().ok()?, sections))
}

/// Gets the same page from several sections. `url` makes the address from the section and page.
async fn sections(cursor: Option<String>, url: impl Fn(&str, u32) -> String) -> Result<VideoPage> {
    let (number, sections) = read_cursor(cursor.as_deref()).ok_or(Error::NotFound)?;
    let pages = sections.iter().map(|section| {
        let url = url(SECTIONS[*section], number);
        async move { list::page(&read(Request::get(url).without_login()).await?) }
    });
    mix(number, sections.iter().copied().zip(join_all(pages).await))
}

/// The front pages, which are different for someone who is logged in.
///
/// Each address with a section switches the account to it, and those without one lead there. The site's
/// own menu does the same. So this loads one after another, and the straight one first says so.
async fn front_pages(cursor: Option<String>) -> Result<VideoPage> {
    let (number, sections) = read_cursor(cursor.as_deref()).ok_or(Error::NotFound)?;
    let mut pages = Vec::new();
    let mut failed = None;
    for section in sections {
        let page = match &failed {
            None => front_page(SECTIONS[section], number).await,
            // The site may have had enough.
            Some(error) => Err(Error::clone(error)),
        };
        failed = page.as_ref().err().cloned();
        pages.push((section, page));
    }
    mix(number, pages)
}

async fn front_page(section: &str, number: u32) -> Result<(Vec<VideoItem>, bool)> {
    if section.is_empty() {
        let first = page(&format!("{SITE}/?straight=")).await?;
        if number == 1 {
            return list::page(&first);
        }
    }
    let number = if number == 1 { String::new() } else { format!("/{number}") };
    list::page(&page(&format!("{SITE}{section}{number}")).await?)
}

/// Shows sections in turn: one video of each, and so on.
fn mix(
    number: u32,
    pages: impl IntoIterator<Item = (usize, Result<(Vec<VideoItem>, bool)>)>,
) -> Result<VideoPage> {
    let (mut lists, mut more, mut failed) = (Vec::new(), Vec::new(), None);
    for (section, page) in pages {
        match page {
            Ok((items, has_more)) => {
                lists.push(items);
                if has_more {
                    more.push(section.to_string());
                }
            }
            Err(error) => {
                log::warn!("section {section} is missing: {error:?}");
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
    let next = (!more.is_empty()).then(|| format!("{}:{}", number + 1, more.join(",")));
    Ok(VideoPage { items, next })
}

/// Fetches a page. Everything on it is also in one large JSON object.
async fn page(url: &str) -> Result<Value> {
    read(Request::get(url)).await
}

async fn read(request: Request) -> Result<Value> {
    initials(&request.send().await?.text())
}

fn initials(page: &str) -> Result<Value> {
    if page.contains(r#""isAgeVerificationRequired":true"#)
        && !page.contains(r#""isAgeVerified":true"#)
    {
        return Err(Error::Blocked(Block::AgeCheck));
    }
    let (_, json) = page.split_once("window.initials").or_changed("no window.initials")?;
    let (_, json) = json.split_once('=').or_changed("no value in window.initials")?;
    let mut values = serde_json::Deserializer::from_str(json).into_iter();
    Ok(values.next().or_changed("window.initials is empty")??)
}

curiosa_plugin::export!(XHamster);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_addresses() {
        let id = |url| match XHamster::parse_url(url) {
            Some(Link::Video(id)) => Some(id),
            _ => None,
        };
        assert_eq!(
            id("https://xhamster.com/videos/a-title-xhAb12?x").as_deref(),
            Some("a-title-xhAb12")
        );
        assert_eq!(id("https://de.xhamster.com/videos/xhAb12").as_deref(), Some("xhAb12"));
        assert_eq!(id("https://xhamster.com/shorts/a-xhAb12").as_deref(), Some("a-xhAb12"));
        assert_eq!(id("https://xhamster.com/videos/a/b"), None);
        assert_eq!(id("https://notxhamster.com/videos/xhAb12"), None);
    }

    #[test]
    fn remembers_which_sections_have_more() {
        assert_eq!(read_cursor(None), Some((1, vec![0, 1, 2])));
        assert_eq!(read_cursor(Some("3:0,2")), Some((3, vec![0, 2])));
        for broken in ["", "3", "3:", "3:9", "x:1"] {
            assert_eq!(read_cursor(Some(broken)), None, "{broken}");
        }
    }

    #[test]
    fn notices_the_age_check() {
        let page = r#"window.initials={"isAgeVerified":false,"isAgeVerificationRequired":true};"#;
        assert_eq!(initials(page), Err(Error::Blocked(Block::AgeCheck)));
        let page = r#"window.initials={"isAgeVerified":true,"isAgeVerificationRequired":true};"#;
        assert!(initials(page).is_ok());
    }
}
