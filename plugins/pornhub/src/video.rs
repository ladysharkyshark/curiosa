use curiosa_plugin::*;
use scraper::{ElementRef, Html};
use serde_json::Value;

use crate::list::{self, all, first};
use crate::{SITE, intro, send};

/// The player's settings, which are JSON in a script.
pub fn settings(page: &str) -> Result<Value> {
    let (_, script) = page.split_once("var flashvars_").or_changed("no player settings")?;
    let (_, json) = script.split_once('=').or_changed("no value in the player settings")?;
    let mut values = serde_json::Deserializer::from_str(json).into_iter();
    Ok(values.next().or_changed("empty player settings")??)
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(Into::into)
}

/// Some numbers are strings.
fn number(value: &Value) -> Option<u32> {
    value.as_str().map_or_else(|| value.as_u64()?.try_into().ok(), |text| text.parse().ok())
}

fn is_files_url(url: &str) -> bool {
    url.contains("/video/get_media")
}

/// Where the list of MP4 files is.
pub fn files_url(settings: &Value) -> Option<&str> {
    let definitions = settings["mediaDefinitions"].as_array()?;
    definitions.iter().filter_map(|entry| entry["videoUrl"].as_str()).find(|url| is_files_url(url))
}

/// Of the best stream.
pub fn height(streams: &[Stream]) -> Option<u32> {
    let height = streams.iter().filter_map(|stream| match stream.quality {
        Quality::Height(height) => Some(height),
        Quality::Adaptive => None,
    });
    height.max()
}

/// The address of the page of a video.
pub fn url(id: &str) -> String {
    format!("{SITE}/view_video.php?viewkey={id}")
}

pub fn streams(definitions: &Value) -> Vec<Stream> {
    let definitions = definitions.as_array().into_iter().flatten();
    let stream = |entry: &Value| {
        let url = text(&entry["videoUrl"]).filter(|url| !is_files_url(url))?;
        let hls = url.split('?').next()?.ends_with(".m3u8");
        Some(Stream {
            protocol: if hls { Protocol::Hls } else { Protocol::File },
            // A list means that all of them are in one playlist.
            quality: number(&entry["quality"]).map_or(Quality::Adaptive, Quality::Height),
            codec: Some(Codec::H264),
            // The servers refuse requests without it.
            headers: vec![Header { name: "Referer".into(), value: format!("{SITE}/") }],
            url,
        })
    };
    definitions.filter_map(stream).collect()
}

/// The number that the site uses for this video in some addresses.
pub fn number_of(page: &str) -> Option<&str> {
    let (_, rest) = page.split_once("var flashvars_")?;
    let number = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    (!number.is_empty()).then_some(number)
}

/// `2025-10-22T16:28:06+00:00`. Only the day matters.
fn date(text: &str) -> Option<Timestamp> {
    let mut parts = text.split('T').next()?.split('-').map(|part| part.parse::<u64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1970..3000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Years that start in March have the leap day at their end.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1;
    days.checked_sub(719_468).map(|days| days * 86_400)
}

/// The exact numbers, which the page has for search engines.
fn exact(page: ElementRef) -> Value {
    let scripts = all(page, r#"script[type="application/ld+json"]"#);
    let mut values = scripts
        .into_iter()
        .filter_map(|script| serde_json::from_str(&script.text().collect::<String>()).ok());
    values.find(|value: &Value| value["@type"] == "VideoObject").unwrap_or_default()
}

fn views(exact: &Value) -> Option<u64> {
    let counters = exact["interactionStatistic"].as_array()?;
    let is_views = |counter: &&Value| {
        counter["interactionType"].as_str().is_some_and(|kind| kind.ends_with("/WatchAction"))
    };
    counters.iter().find(is_views)?["userInteractionCount"].as_u64()
}

/// A link with a picture in it, or next to it.
fn creator(link: ElementRef, picture: Option<ElementRef>) -> Option<CreatorItem> {
    let avatar = picture.and_then(|image| image.attr("src")).map(Into::into);
    Some(CreatorItem { avatar, ..list::creator(link)? })
}

/// `files` is the answer from [`files_url`], or empty.
pub fn video(
    id: String,
    url: String,
    page: &str,
    settings: &Value,
    files: &str,
    now: Timestamp,
) -> Result<Video> {
    let title = text(&settings["video_title"]).or_changed("no title")?;
    let mut streams = streams(&settings["mediaDefinitions"]);
    // An empty list means that the site has none for us.
    if let Ok(files) = serde_json::from_str(files) {
        streams.extend(self::streams(&files));
    }
    let height = height(&streams);
    let subtitle = text(&settings["closedCaptionsFile"]).map(|url| {
        let url = if url.starts_with('/') { format!("{SITE}{url}") } else { url };
        Subtitle { url, language: None, name: None }
    });
    let media = if !streams.is_empty() {
        Ok(Media {
            streams,
            subtitles: subtitle.into_iter().collect(),
            intro: intro::of_page(page),
        })
    } else if settings["video_unavailable_country"] == "true" {
        Err(Error::Blocked(Block::Region))
    } else if settings["video_unavailable"] == "true" {
        Err(Error::NotFound)
    } else {
        Err(Error::SiteChanged("no streams".into()))
    };

    let page = Html::parse_document(page);
    let root = page.root_element();
    let exact = exact(root);
    let uploader = first(root, ".userRow .usernameWrap a[href]");
    let mut tags: Vec<String> = Vec::new();
    for tag in all(root, ".categoriesWrapper a.item, .tagsWrapper a.item") {
        let tag = list::text(tag).unwrap_or_default().to_lowercase();
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    // The site's own category. The tags below it are words that the uploader chose.
    let categories = all(root, ".categoriesWrapper a.item:not(.isTag)");
    let ai = categories.into_iter().filter_map(list::text).any(|name| name == "Ai");
    let performers = all(root, ".pornstarsWrapper a.pstar-list-btn");
    Ok(Video {
        item: VideoItem {
            thumbnail: text(&settings["image_url"]),
            duration: number(&settings["video_duration"]),
            height,
            views: views(&exact),
            uploaded: exact["uploadDate"].as_str().and_then(date),
            creator: uploader
                .and_then(|link| creator(link, first(root, ".userAvatar img")))
                .map(|who| CreatorItem { ai: list::has_ai_icon(root, ".userRow"), ..who }),
            ai,
            ..VideoItem::new(id, title)
        },
        url,
        // Its own is the same text for every video.
        description: None,
        liked: None,
        view_ticket: send::view_ticket(settings),
        niches: vec![],
        performers: performers
            .into_iter()
            .filter_map(|link| creator(link, first(link, "img")))
            .collect(),
        tags,
        // Nice to have, so a change there should not stop the video.
        related: list::videos(&page, "#relatedVideosListing", now).unwrap_or_default().0,
        media,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../tests/video.html");

    #[test]
    fn reads_a_video() {
        let settings = settings(PAGE).unwrap();
        assert!(
            files_url(&settings).unwrap().starts_with("https://www.pornhub.com/video/get_media")
        );
        let files = r#"[{"quality":"1080","videoUrl":"https:\/\/x\/1080.mp4?a","format":"mp4"}]"#;
        let video = video("1".into(), "u".into(), PAGE, &settings, files, 1_800_000_000).unwrap();

        let item = video.item;
        assert_eq!((item.title.as_str(), item.duration), ("Sample Video; Title 1", Some(850)));
        assert_eq!((item.height, item.views), (Some(1080), Some(20_142_894)));
        assert_eq!(item.uploaded, Some(1_761_091_200));
        let creator = item.creator.unwrap();
        assert_eq!(
            (creator.id.as_str(), creator.name.as_str()),
            ("model/sample-model-1", "Sample Name 1")
        );
        assert!(creator.avatar.is_some());
        assert_eq!(video.performers[0].name, "Sample Name 2");
        assert_eq!(video.tags, ["big ass", "role play", "massage sex"]);
        assert_eq!(video.related.len(), 1);

        let media = video.media.unwrap();
        assert!(media.intro.is_some());
        let subtitle =
            "https://www.pornhub.com/video/caption/867512562?language_id=1&caption_type=0";
        assert_eq!(media.subtitles[0].url, subtitle);
        let kinds: Vec<_> = media.streams.iter().map(|s| (s.protocol, s.quality)).collect();
        assert_eq!(
            kinds,
            [
                (Protocol::Hls, Quality::Height(1080)),
                (Protocol::Hls, Quality::Height(720)),
                (Protocol::File, Quality::Height(1080)),
            ]
        );
    }

    #[test]
    fn knows_what_was_made_with_ai() {
        let settings = settings(PAGE).unwrap();
        let read = |page: &str| {
            let item = video("1".into(), "u".into(), page, &settings, "", 0).unwrap().item;
            (item.ai, item.creator.unwrap().ai)
        };
        assert_eq!(read(PAGE), (false, false));
        let ai = |class| format!(r#"<a class="{class}" href="/video/search?search=ai">Ai</a>"#);
        let category = PAGE.replace("<p>Categories&nbsp;</p>", &ai("item"));
        assert_eq!(read(&category), (true, false));
        // Someone else's word for it.
        assert_eq!(read(&PAGE.replace("<p>Tags</p>", &ai("item isTag"))), (false, false));
        let icon = r#"class="bolded">Sample Name 1</a><i class="ph-icon-ai tooltipTrig"></i>"#;
        let creator = PAGE.replace(r#"class="bolded">Sample Name 1</a>"#, icon);
        assert_eq!(read(&creator), (false, true));
    }

    #[test]
    fn plays_without_files() {
        let settings = settings(PAGE).unwrap();
        let video = video("1".into(), "u".into(), PAGE, &settings, "[]", 0).unwrap();
        assert_eq!(video.media.unwrap().streams.len(), 2);
        assert_eq!(number_of(PAGE), Some("943432182"));
    }

    #[test]
    fn notices_a_changed_page() {
        assert!(matches!(settings("<html>"), Err(Error::SiteChanged(_))));
        assert!(matches!(settings("var flashvars_1 = oops"), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn reads_dates() {
        assert_eq!(date("1970-01-01T00:00:00"), Some(0));
        assert_eq!(date("2024-02-29"), Some(1_709_164_800));
        assert_eq!(date("2024-13-01"), None);
        assert_eq!(date(""), None);
    }
}
