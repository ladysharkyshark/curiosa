use curiosa_plugin::*;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

use crate::{SITE, is_id};

pub fn all<'a>(element: ElementRef<'a>, selector: &str) -> Vec<ElementRef<'a>> {
    element.select(&Selector::parse(selector).expect("a valid selector")).collect()
}

pub fn first<'a>(element: ElementRef<'a>, selector: &str) -> Option<ElementRef<'a>> {
    all(element, selector).into_iter().next()
}

fn one_line<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    let words: Vec<_> = texts.flat_map(str::split_whitespace).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The text of an element, on one line.
pub fn text(element: ElementRef) -> Option<String> {
    one_line(element.text())
}

/// The same without the text of the elements in it.
pub fn own_text(element: ElementRef) -> Option<String> {
    one_line(element.children().filter_map(|node| node.value().as_text().map(|text| &**text)))
}

/// Text from the site's JSON, which is escaped like HTML.
pub fn plain(value: &Value) -> Option<String> {
    let html = value.as_str()?;
    // Most have nothing to decode, and the lists are long.
    if !html.contains(['&', '<']) {
        return one_line([html].into_iter());
    }
    text(Html::parse_fragment(html).root_element())
}

/// The IDs on a page, for the log when something is missing.
pub fn ids(page: ElementRef) -> String {
    let ids = all(page, "[id]").into_iter().filter_map(|element| element.attr("id"));
    // Those with a number are for a single video or person.
    let ids = ids.filter(|id| !id.contains(|c: char| c.is_ascii_digit()));
    ids.take(60).collect::<Vec<_>>().join(", ")
}

/// How a card is built, for the log: only tags, classes and the names of attributes.
fn shape(card: ElementRef) -> String {
    let element = |element: ElementRef| {
        let classes = element.value().classes().map(|class| format!(".{class}"));
        let names = element.value().attrs().map(|(name, _)| format!(" {name}"));
        element.value().name().to_owned() + &classes.chain(names).collect::<String>()
    };
    let parts = std::iter::once(card).chain(all(card, "*")).take(40).map(element);
    parts.collect::<Vec<_>>().join("\n").replace(|c: char| c.is_ascii_digit(), "0")
}

/// The videos on a page with a list, and whether another page follows.
pub fn page(html: &str, now: Timestamp) -> Result<(Vec<VideoItem>, bool)> {
    let page = Html::parse_document(html);
    let page = page.root_element();
    // The list of the best videos comes from a newer version of the site.
    let Some(list) = first(page, "#content .mozaique, .video-listing.mozaique") else {
        // "No video match with this search."
        if first(page, "#content > h3").is_some() {
            return Ok((vec![], false));
        }
        log::debug!("no list of videos on the page, only {}", ids(page));
        return Err(Error::SiteChanged("no list of videos".into()));
    };
    let cards = all(list, ".thumb-block");
    let items: Vec<_> = cards.iter().filter_map(|card| card_video(*card, now)).collect();
    if let Some(card) = cards.iter().find(|card| card_video(**card, now).is_none()) {
        let (unread, all) = (cards.len() - items.len(), cards.len());
        log::debug!("can't read {unread} of {all} videos, such as\n{}", shape(*card));
        if items.is_empty() {
            return Err(Error::SiteChanged("no video in the list can be read".into()));
        }
    }
    Ok((items, first(page, ".pagination a.next-page, .pagination a.next").is_some()))
}

fn card_video(card: ElementRef, now: Timestamp) -> Option<VideoItem> {
    let link = first(card, ".title a[href]")?;
    let id = video_id(link.attr("href")?)?;
    // The text of the link also has the length.
    let title = link.attr("title").or_else(|| first(card, ".title[title]")?.attr("title"));
    let title = title.map(str::trim).filter(|title| !title.is_empty())?;
    let image = first(card, ".thumb img");
    // On some lists a script picks the picture, from these numbers if the card has them.
    let number = image.and_then(|image| image.attr("data-thumbs")?.split(',').next());
    let number = number.filter(|number| number.parse::<u8>().is_ok()).unwrap_or("1");
    let image = |name| image?.attr(name).and_then(|url| address(&url.replace("THUMBNUM", number)));
    let preview = || {
        let data: Value = serde_json::from_str(card.attr("data-video")?).ok()?;
        address(data["previewVideo"].as_str()?)
    };
    let text = |selector| first(card, selector).and_then(text);
    // Views and age have no class of their own in most lists.
    let details =
        || all(card, ".metadata span:not(.name), .views-count").into_iter().filter_map(own_text);
    Some(VideoItem {
        thumbnail: image("data-src"),
        preview: image("data-pvv").or_else(preview),
        duration: text(".duration").and_then(|text| duration(&text)),
        height: text(".video-hd-mark, .video-sd-mark").and_then(|text| height(&text)),
        views: details().find_map(|text| count(&text)),
        uploaded: details().find_map(|text| ago(&text, now)),
        creator: first(card, ".metadata a[href], .video-metadata a.name[href]").and_then(creator),
        ..VideoItem::new(id, title)
    })
}

/// Reads a list in JSON, such as the related videos.
pub fn videos(list: &Value, now: Timestamp) -> Result<Vec<VideoItem>> {
    let list = list.as_array().or_changed("no list of videos")?;
    // By how the site's script uses it, this marks paid videos. None had it so far.
    let list: Vec<_> = list.iter().filter(|video| video["pm"] != true).collect();
    let items: Vec<_> = list.iter().filter_map(|video| json_video(video, now)).collect();
    if let Some(video) = list.iter().find(|video| json_video(video, now).is_none()) {
        let (unread, all) = (list.len() - items.len(), list.len());
        log::debug!("can't read {unread} of {all} videos, such as {}", json_shape(video));
        if items.is_empty() {
            return Err(Error::SiteChanged("no video in the list can be read".into()));
        }
    }
    Ok(items)
}

fn json_video(video: &Value, now: Timestamp) -> Option<VideoItem> {
    let id = video["eid"].as_str().filter(|id| is_id(id))?;
    let text = |key: &str| video[key].as_str();
    let has = |key: &str| video[key] == 1;
    let name = plain(&video["pn"]);
    let rating = text("r").and_then(|text| text.strip_suffix('%')?.trim().parse().ok());
    Some(VideoItem {
        thumbnail: text("i").and_then(address),
        preview: text("ipu").and_then(address),
        duration: text("d").and_then(duration),
        // In this order, because one with 1440p only said that.
        height: [("td", 1440), ("hp", 1080), ("hm", 720)]
            .into_iter()
            .find_map(|(key, height)| has(key).then_some(height)),
        views: text("n").and_then(count),
        rating: rating.filter(|rating| *rating <= 100),
        uploaded: text("ut").and_then(|text| ago(text, now)),
        creator: text("pu").and_then(creator_id).zip(name).map(|(id, name)| CreatorItem {
            id,
            name,
            avatar: None,
            ai: false,
        }),
        ..VideoItem::new(id, plain(&video["tf"]).or_else(|| plain(&video["t"]))?)
    })
}

/// An address of a picture or clip, unless a script has to fill something in.
pub fn address(url: &str) -> Option<String> {
    (url.starts_with("https://") && !url.contains("THUMBNUM")).then(|| url.into())
}

/// The path of an address on the site, or a path as it is.
fn path(url: &str) -> Option<&str> {
    url.strip_prefix(SITE).unwrap_or(url).strip_prefix('/')?.split(['?', '#']).next()
}

/// From `/video.abc123/title`, or `/video123/title` for old addresses. There can be more in between.
pub fn video_id(url: &str) -> Option<String> {
    let start = path(url)?.split('/').next()?.strip_prefix("video")?;
    let (id, old) = start.strip_prefix('.').map_or((start, true), |id| (id, false));
    let fine = is_id(id) && (!old || id.bytes().all(|byte| byte.is_ascii_digit()));
    fine.then(|| id.into())
}

/// From a link to a channel, pornstar or someone else.
pub fn creator(link: ElementRef) -> Option<CreatorItem> {
    let name = first(link, ".name").unwrap_or(link);
    Some(CreatorItem {
        id: creator_id(link.attr("href")?)?,
        name: text(name)?,
        avatar: None,
        ai: false,
    })
}

const KINDS: [&str; 8] = [
    "channels",
    "pornstars",
    "models",
    "profiles",
    "amateurs",
    "amateur-channels",
    "model-channels",
    "pornstar-channels",
];

/// The kind and name, such as `pornstars/name`. Links to channels only have the name, and then this
/// adds the kind, so that each has one ID.
pub fn creator_id(url: &str) -> Option<String> {
    let mut parts = path(url)?.split('/').filter(|part| !part.is_empty());
    let (kind, name) = (parts.next()?, parts.next());
    let (kind, name) = match name {
        Some(name) => (kind, name),
        None => ("channels", kind),
    };
    let fine = KINDS.contains(&kind)
        && !KINDS.contains(&name)
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
    fine.then(|| format!("{kind}/{name}"))
}

/// `1 h 20 min`, `10 min` or `88 sec`, in seconds.
pub fn duration(text: &str) -> Option<u32> {
    let words: Vec<_> = text.split_whitespace().collect();
    let parts = words.chunks(2).map(|part| {
        let [number, unit] = part else { return None };
        let unit = match *unit {
            "h" => 60 * 60,
            "min" => 60,
            "sec" => 1,
            _ => return None,
        };
        number.parse::<u32>().ok()?.checked_mul(unit)
    });
    let parts: Vec<u32> = parts.collect::<Option<_>>()?;
    let sum = parts.iter().try_fold(0u32, |sum, part| sum.checked_add(*part))?;
    (!parts.is_empty()).then_some(sum)
}

/// `1080p`.
pub fn height(text: &str) -> Option<u32> {
    if text.eq_ignore_ascii_case("4k") {
        return Some(2160);
    }
    text.strip_suffix('p')?.parse().ok()
}

/// `813`, `1,234`, `20.4k` or `1.2M`.
pub fn count(text: &str) -> Option<u64> {
    let text = text.trim().replace(',', "");
    let (number, factor) = match text.char_indices().last()? {
        (end, 'k' | 'K') => (&text[..end], 1e3),
        (end, 'M') => (&text[..end], 1e6),
        (end, 'B') => (&text[..end], 1e9),
        _ => (text.as_str(), 1.0),
    };
    if !number.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let number: f64 = number.parse().ok()?;
    Some((number * factor).round() as u64)
}

/// `6 days ago`. The site only says it that roughly.
pub fn ago(text: &str, now: Timestamp) -> Option<Timestamp> {
    const DAY: u64 = 24 * 60 * 60;
    let mut words = text.strip_suffix(" ago")?.split(' ');
    let number: u64 = words.next()?.parse().ok()?;
    let unit = match words.next()?.trim_end_matches('s') {
        "second" | "sec" => 1,
        "minute" | "min" => 60,
        "hour" | "h" => 60 * 60,
        "day" => DAY,
        "week" => 7 * DAY,
        "month" => 30 * DAY,
        "year" => 365 * DAY,
        _ => return None,
    };
    now.checked_sub(number.checked_mul(unit)?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: Timestamp = 1_800_000_000;
    const DAY: u64 = 86_400;

    #[test]
    fn reads_search_results() {
        let (items, more) = page(include_str!("../tests/search.html"), NOW).unwrap();
        assert!(more);
        assert_eq!(items.len(), 3);
        let first = &items[0];
        assert_eq!((first.id.as_str(), first.title.as_str()), ("oabcdef1234", "Sample & Title 1"));
        assert_eq!((first.duration, first.height), (Some(600), Some(1440)));
        assert_eq!((first.views, first.uploaded), (Some(109_300), Some(NOW - 7 * DAY)));
        assert!(first.thumbnail.as_ref().unwrap().ends_with("xv_3_t.jpg"));
        assert!(first.preview.as_ref().unwrap().ends_with("preview.mp4"));
        let creator = first.creator.as_ref().unwrap();
        let creator = (creator.id.as_str(), creator.name.as_str());
        assert_eq!(creator, ("channels/sample_channel_1", "Sample Channel 1"));
        let second = &items[1];
        assert_eq!((second.duration, second.height, second.views), (Some(4800), None, Some(950)));
        assert_eq!(second.creator.as_ref().unwrap().id, "profiles/sample-user-1");
        let third = &items[2];
        assert_eq!((third.duration, third.height), (Some(88), Some(360)));
        assert_eq!((third.views, third.uploaded), (Some(46_300_000), None));
        assert_eq!(third.creator, None);
    }

    #[test]
    fn finds_ids_in_longer_addresses() {
        let (items, _) = page(include_str!("../tests/front.html"), NOW).unwrap();
        let ids: Vec<_> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["oabcdef1234", "uabcdef5678"]);
        assert_eq!(video_id("/video123/a").as_deref(), Some("123"));
        assert_eq!(video_id("/video.123/a").as_deref(), Some("123"));
        assert_eq!(video_id("/videos/a"), None);
        assert_eq!(video_id("/video./a"), None);
    }

    #[test]
    fn fills_in_the_number_of_a_picture() {
        let thumbnail = |thumbs: &str| {
            let html = format!(
                r#"<div id="content"><div class="mozaique"><div class="thumb-block">
                <div class="thumb"><img data-src="https://thumb.example/a/xv_THUMBNUM_t.jpg" {thumbs}></div>
                <p class="title"><a href="/video.oabcdef1234/1/THUMBNUM/a" title="Sample">Sample</a></p>
                </div></div></div>"#
            );
            page(&html, NOW).unwrap().0.remove(0).thumbnail.unwrap()
        };
        assert_eq!(thumbnail(""), "https://thumb.example/a/xv_1_t.jpg");
        assert_eq!(thumbnail(r#"data-thumbs="17,29""#), "https://thumb.example/a/xv_17_t.jpg");
        assert_eq!(thumbnail(r#"data-thumbs="""#), "https://thumb.example/a/xv_1_t.jpg");
    }

    #[test]
    fn does_not_take_a_name_for_views() {
        let html = r#"<div id="content"><div class="mozaique"><div class="thumb-block">
            <p class="title"><a href="/video.oabcdef1234/a" title="Sample">Sample</a></p>
            <p class="metadata"><a href="/profiles/420"><span class="name">420</span></a>
            <span>1.2k <span>Views</span></span></p></div></div></div>"#;
        let (items, _) = page(html, NOW).unwrap();
        assert_eq!(items[0].views, Some(1200));
        assert_eq!(items[0].creator.as_ref().unwrap().name, "420");
    }

    #[test]
    fn reads_the_newer_list() {
        let (items, more) = page(include_str!("../tests/best.html"), NOW).unwrap();
        assert!(more);
        let item = &items[0];
        assert_eq!((item.id.as_str(), item.title.as_str()), ("oabcdef3456", "Sample Title 4"));
        assert_eq!((item.duration, item.height), (Some(1080), Some(1080)));
        assert_eq!(item.views, Some(3_400_000));
        assert!(item.thumbnail.is_some() && item.preview.is_some());
        assert_eq!(item.creator.as_ref().unwrap().name, "Sample Channel 1");
    }

    #[test]
    fn tells_nothing_found_from_a_changed_page() {
        assert_eq!(page(include_str!("../tests/nothing.html"), NOW), Ok((vec![], false)));
        assert!(matches!(page("<p>", NOW), Err(Error::SiteChanged(_))));
        let changed = r#"<div id="content"><div class="mozaique"><div class="thumb-block">"#;
        assert!(matches!(page(changed, NOW), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn reads_lists_in_json() {
        let answer: Value = serde_json::from_str(include_str!("../tests/videos.json")).unwrap();
        let items = videos(&answer["videos"], NOW).unwrap();
        assert_eq!(
            (items[0].id.as_str(), items[0].title.as_str()),
            ("oabcdef1234", "Sample & Title 1")
        );
        assert_eq!((items[0].height, items[0].rating), (Some(1080), Some(99)));
        assert_eq!((items[0].views, items[0].uploaded), (Some(8_100_000), Some(NOW - 30 * DAY)));
        assert_eq!(items[0].creator.as_ref().unwrap().id, "channels/sample_channel_1");
        assert!(videos(&json!([{ "pm": true }]), NOW).unwrap().is_empty());
        assert!(matches!(videos(&json!([{}]), NOW), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn recognises_creators() {
        assert_eq!(creator_id("/some_one").as_deref(), Some("channels/some_one"));
        assert_eq!(creator_id("/channels/some_one").as_deref(), Some("channels/some_one"));
        let url = "https://www.xvideos.com/models/some-one?a#b";
        assert_eq!(creator_id(url).as_deref(), Some("models/some-one"));
        for other in ["/", "/tags/a", "/models", "/models/", "/models/..", "a"] {
            assert_eq!(creator_id(other), None, "{other}");
        }
    }

    #[test]
    fn reads_rough_numbers() {
        assert_eq!(duration("2 h"), Some(7200));
        assert_eq!(duration("10"), None);
        assert_eq!(duration(""), None);
        assert_eq!(count("1,234"), Some(1234));
        assert_eq!(count("nan"), None);
        assert_eq!(count("10 min"), None);
        assert_eq!(ago("30 hours ago", NOW), Some(NOW - 30 * 3600));
        assert_eq!(ago("just now", NOW), None);
        assert_eq!(plain(&"caf&eacute; &lbrack;a&rsqb;".into()).as_deref(), Some("café [a]"));
    }
}
