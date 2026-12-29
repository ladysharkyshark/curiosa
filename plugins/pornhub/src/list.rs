use curiosa_plugin::*;
use scraper::{ElementRef, Html, Selector};

use crate::{SITE, is_id};

pub fn all<'a>(element: ElementRef<'a>, selector: &str) -> Vec<ElementRef<'a>> {
    element.select(&Selector::parse(selector).expect("a valid selector")).collect()
}

pub fn first<'a>(element: ElementRef<'a>, selector: &str) -> Option<ElementRef<'a>> {
    all(element, selector).into_iter().next()
}

/// The text of an element, on one line.
pub fn text(element: ElementRef) -> Option<String> {
    let words: Vec<_> = element.text().flat_map(str::split_whitespace).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// How an element is built, for the log: tags, classes, the names of attributes and where links go, but
/// no texts or names.
pub fn shape(element: ElementRef) -> String {
    fn add(element: ElementRef, depth: usize, lines: &mut Vec<String>) {
        // Enough to see what changed.
        if lines.len() == 40 {
            lines.push("…".into());
        }
        if lines.len() > 40 {
            return;
        }
        let mut line = "  ".repeat(depth) + element.value().name();
        for (name, value) in element.value().attrs() {
            line += &match name {
                "class" => value.split_whitespace().map(|class| format!(".{class}")).collect(),
                // Only `/model/…`.
                "href" => {
                    match value.strip_prefix(SITE).unwrap_or(value).split(['/', '?']).nth(1) {
                        Some(kind) => format!(" href=/{kind}/…"),
                        None => " href=…".into(),
                    }
                }
                name => format!(" {name}"),
            };
        }
        if element
            .children()
            .filter_map(|node| node.value().as_text())
            .any(|t| !t.trim().is_empty())
        {
            line += " (text)";
        }
        // Numbers can be the ID of someone.
        lines.push(line.replace(|c: char| c.is_ascii_digit(), "0"));
        element.child_elements().for_each(|child| add(child, depth + 1, lines));
    }
    let mut lines = Vec::new();
    add(element, 0, &mut lines);
    lines.join("\n")
}

/// The IDs on a page, for the log when one is missing.
pub fn ids(page: ElementRef) -> String {
    let ids = all(page, "div[id], section[id], ul[id]").into_iter().filter_map(|e| e.attr("id"));
    // Those with a number are for a single video or person.
    let ids = ids.filter(|id| !id.contains(|c: char| c.is_ascii_digit()));
    ids.take(60).collect::<Vec<_>>().join(", ")
}

/// The videos in the list with this selector, and whether another page follows.
pub fn videos(page: &Html, list: &str, now: Timestamp) -> Result<(Vec<VideoItem>, bool)> {
    let page = page.root_element();
    let list = first(page, list).ok_or_else(|| {
        log::debug!("no {list} on the page, only {}", ids(page));
        Error::SiteChanged("no list of videos".into())
    })?;
    // Adverts have no key.
    let cards = all(list, "li[data-video-vkey]");
    let items: Vec<_> = cards.iter().filter_map(|card| video(*card, now)).collect();
    let mut unread = cards.iter().filter(|card| !is_paid(**card) && video(**card, now).is_none());
    let example = unread.next();
    if let Some(card) = example {
        let count = 1 + unread.count();
        log::debug!("can't read {count} of {} videos, such as\n{}", cards.len(), shape(*card));
    }
    if items.is_empty() && example.is_some() {
        return Err(Error::SiteChanged("no video in the list can be read".into()));
    }
    Ok((items, first(page, "li.page_next a[href]").is_some()))
}

/// How many pages a list has, from the call `loadMoreData('…', '12', '1')` of its button for more. `path` is a
/// part of the address in it.
pub fn button_pages(page: &Html, path: &str) -> u32 {
    let button = first(page.root_element(), &format!("#moreDataBtn[onclick*='{path}']"));
    let call = button.and_then(|button| button.attr("onclick")).unwrap_or_default();
    call.split('\'').nth(3).and_then(|number| number.parse().ok()).unwrap_or(1)
}

fn is_paid(card: ElementRef) -> bool {
    first(card, "i.premiumIcon, a.linkVideoThumb[href^='javascript:']").is_some()
}

fn video(card: ElementRef, now: Timestamp) -> Option<VideoItem> {
    let id = card.attr("data-video-vkey").filter(|id| is_id(id) && !is_paid(card))?;
    let link = first(card, "a[href*='viewkey='][title]")?;
    let image = first(card, "img.thumb");
    let image = |name| image?.attr(name).filter(|url| !url.is_empty()).map(str::to_owned);
    let text = |selector| first(card, selector).and_then(text);
    Some(VideoItem {
        thumbnail: image("data-mediumthumb").or_else(|| image("src")),
        preview: image("data-mediabook"),
        duration: text("var.duration").and_then(|text| duration(&text)),
        views: text(".views var").and_then(|text| count(&text)),
        uploaded: text("var.added").and_then(|text| ago(&text, now)),
        creator: first(card, ".usernameWrap a[href]")
            .and_then(creator)
            .map(|creator| CreatorItem { ai: has_ai_icon(card, ""), ..creator }),
        // Only for someone who is logged in. It doesn't say how far they watched.
        watched: first(card, ".watchedVideo").map(|_| Watched { position: None, finished: true }),
        ..VideoItem::new(id, link.attr("title")?)
    })
}

/// Whether something in here says that a creator "was generated using AI".
pub fn has_ai_icon(element: ElementRef, inside: &str) -> bool {
    first(element, &format!("{inside} i.ph-icon-ai")).is_some()
}

/// From a link to a model, pornstar, channel or user. The ID is the path.
pub fn creator(link: ElementRef) -> Option<CreatorItem> {
    let id = creator_id(link.attr("href")?)?;
    Some(CreatorItem { id, name: text(link)?, avatar: None, ai: false })
}

/// The first two parts of a path, such as `model/name`.
pub fn creator_id(url: &str) -> Option<String> {
    let path = url.strip_prefix(SITE).unwrap_or(url).strip_prefix('/')?;
    let mut parts = path.split(['?', '#']).next()?.split('/');
    let (kind, name) = (parts.next()?, parts.next()?);
    // `..` would lead to another page, and `%2e` is a dot too.
    let only_dots = name.to_ascii_lowercase().replace("%2e", ".").trim_matches('.').is_empty();
    let fine = ["model", "pornstar", "channels", "users"].contains(&kind)
        && !only_dots
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.%".contains(&byte));
    fine.then(|| format!("{kind}/{name}"))
}

/// `1:02:03` in seconds.
fn duration(text: &str) -> Option<u32> {
    text.split(':')
        .try_fold(0u32, |all, part| all.checked_mul(60)?.checked_add(part.trim().parse().ok()?))
}

/// `813`, `1,234`, `2.4K` or `1.2M`.
pub fn count(text: &str) -> Option<u64> {
    let text = text.trim().replace(',', "");
    let (number, factor) = match text.char_indices().last()? {
        (end, 'K') => (&text[..end], 1e3),
        (end, 'M') => (&text[..end], 1e6),
        (end, 'B') => (&text[..end], 1e9),
        _ => (text.as_str(), 1.0),
    };
    let number: f64 = number.parse().ok()?;
    (number >= 0.0).then_some((number * factor).round() as u64)
}

/// `6 days ago`. The site only says it that roughly.
pub fn ago(text: &str, now: Timestamp) -> Option<Timestamp> {
    const DAY: u64 = 24 * 60 * 60;
    if text.eq_ignore_ascii_case("yesterday") {
        return Some(now - DAY);
    }
    let mut words = text.split(' ');
    let number: u64 = words.next()?.parse().ok()?;
    let unit = match words.next()?.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 60 * 60,
        "day" => DAY,
        "week" => 7 * DAY,
        "month" => 30 * DAY,
        "year" => 365 * DAY,
        _ => return None,
    };
    // Where the site does not know the date, it says "56 years ago".
    let age = number.checked_mul(unit).filter(|age| *age < 30 * 365 * DAY)?;
    now.checked_sub(age)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = 1_800_000_000;
    const DAY: u64 = 86_400;

    fn read(page: &str, list: &str) -> Result<(Vec<VideoItem>, bool)> {
        videos(&Html::parse_document(page), list, NOW)
    }

    #[test]
    fn knows_what_was_watched() {
        let page = include_str!("../tests/my-videos.html");
        let (items, more) = read(page, "#subscriptionsVideosSection").unwrap();
        let finished = |item: &VideoItem| item.watched.as_ref().map(|watched| watched.finished);
        assert_eq!(items.iter().map(finished).collect::<Vec<_>>(), [None, Some(true)]);
        assert!(more);
    }

    #[test]
    fn reads_search_results() {
        let page = include_str!("../tests/search.html");
        let (items, more) = read(page, "#videoSearchResult").unwrap();
        assert!(more);
        assert_eq!(items.len(), 2);
        let first = &items[0];
        assert_eq!(
            (first.id.as_str(), first.title.as_str()),
            ("3f2d894336c6a", "Sample & Title 1")
        );
        assert_eq!(first.duration, Some(13 * 60 + 4));
        assert_eq!(first.views, Some(2400));
        assert_eq!(first.uploaded, Some(NOW - 6 * DAY));
        assert!(first.thumbnail.as_ref().unwrap().ends_with("hmac=ab&validto=3"));
        assert!(first.preview.as_ref().unwrap().contains(".webm?"));
        let creator = first.creator.as_ref().unwrap();
        let creator = (creator.id.as_str(), creator.name.as_str());
        assert_eq!(creator, ("pornstar/sample-pornstar-1", "Sample Name 1"));
        assert_eq!(items[1].duration, Some(5064));
        assert_eq!(items[1].views, Some(813));
        let second = items[1].creator.as_ref().unwrap();
        assert_eq!(second.id, "channels/sample-channel-1");
        // The icon beside the name.
        assert!(!items[0].creator.as_ref().unwrap().ai && second.ai);
    }

    #[test]
    fn reads_the_home_list_without_paid_videos() {
        let (items, more) = read(include_str!("../tests/home.html"), "#videoCategory").unwrap();
        assert!(!more);
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].views, items[0].uploaded), (Some(1_200_000), None));
    }

    #[test]
    fn notices_a_changed_page() {
        assert!(matches!(read("<p>", "#a"), Err(Error::SiteChanged(_))));
        let page = r#"<ul id="a"><li data-video-vkey="1">"#;
        assert!(matches!(read(page, "#a"), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn shows_how_a_page_is_built() {
        let page = r#"<ul id="names"><li class="a b7" title="Ann"><a href="/model/ann?a">Ann</a><b></b>
            </li></ul><div id="user123">"#;
        let page = Html::parse_document(page);
        let entry = first(page.root_element(), "li").unwrap();
        assert_eq!(
            shape(entry).replace(" title.a.b0", ".a.b0 title"),
            "li.a.b0 title\n  a href=/model/… (text)\n  b"
        );
        assert_eq!(ids(page.root_element()), "names");
    }

    #[test]
    fn reads_rough_numbers() {
        assert_eq!(count("1,234"), Some(1234));
        assert_eq!(count(""), None);
        assert_eq!(count("nan"), None);
        assert_eq!(ago("1 month ago", NOW), Some(NOW - 30 * DAY));
        assert_eq!(ago("just now", NOW), None);
    }

    #[test]
    fn recognises_creators() {
        assert_eq!(creator_id("/model/a-b").as_deref(), Some("model/a-b"));
        let url = "https://www.pornhub.com/channels/a/videos?o=da";
        assert_eq!(creator_id(url).as_deref(), Some("channels/a"));
        assert_eq!(creator_id("/view_video.php?viewkey=1"), None);
        assert_eq!(creator_id("/model/"), None);
    }
}
