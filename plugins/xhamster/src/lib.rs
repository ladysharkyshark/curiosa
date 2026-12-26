//! xHamster.

mod creator;
mod list;
mod scramble;
mod video;

use std::collections::HashSet;

use curiosa_plugin::*;
use futures_util::future::join_all;
use serde_json::Value;

const SITE: &str = "https://xhamster.com";

struct XHamster;

impl Plugin for XHamster {
    fn info() -> Info {
        Info {
            id: "xhamster".into(),
            name: "xHamster".into(),
            site_hosts: vec!["xhamster.com".into()],
            media_hosts: vec!["*.xhcdn.com".into(), "*.xhmediacdn.com".into()],
            features: Features::HOME
                | Features::SEARCH
                | Features::CREATORS
                | Features::COMMENTS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER,
            sorts: vec![
                Sort::Relevance,
                Sort::Newest,
                Sort::MostViewed,
                Sort::TopRated,
                Sort::Longest,
            ],
            filters: vec![Filter {
                id: "quality".into(),
                name: "Quality".into(),
                options: [
                    ("720p", "720p or better"),
                    ("1080p", "1080p or better"),
                    ("2160p", "4K"),
                ]
                .map(|(id, name)| FilterOption { id: id.into(), name: name.into() })
                .into(),
            }],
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
        let id = path.strip_prefix("videos/")?.split(['?', '#']).next()?;
        is_id(id).then(|| Link::Video(id.into()))
    }

    async fn home(cursor: Option<String>) -> Result<VideoPage> {
        sections(cursor, |section, page| {
            let page = if page == 1 { String::new() } else { format!("/{page}") };
            format!("{SITE}{section}{page}")
        })
        .await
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
        let page = page(&creator::videos_url(&id, number)?).await?;
        let (items, more) = list::page(&page)?;
        // Only the pages of users have this.
        let more = more || page["maxVideoPages"].as_u64() > Some(number.into());
        Ok(VideoPage { items, next: more.then(|| (number + 1).to_string()) })
    }

    async fn comments(video: String, _: Option<String>) -> Result<CommentPage> {
        if !is_id(&video) {
            return Err(Error::NotFound);
        }
        // How to get the other pages is not known yet.
        let items = video::comments(&page(&format!("{SITE}/videos/{video}")).await?)?;
        Ok(CommentPage { items, next: None })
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
        async move { list::page(&page(&url).await?) }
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
                log(Level::Warn, &format!("section {section} is missing: {error:?}"));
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
    initials(&Request::get(url).send().await?.text())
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
