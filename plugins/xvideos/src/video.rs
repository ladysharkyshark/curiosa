use curiosa_plugin::*;
use scraper::{ElementRef, Html};
use serde_json::Value;

use crate::list::{self, address, all, count, creator_id, first, plain, text};
use crate::{SITE, video_url};

/// Reads the JSON that a script on the page has after this.
fn script_json(page: &str, start: &str) -> Result<Value> {
    let changed = |problem| Error::SiteChanged(format!("{problem} {start}"));
    let (_, json) = page.split_once(start).ok_or_else(|| changed("no"))?;
    let mut values = serde_json::Deserializer::from_str(json).into_iter();
    Ok(values.next().ok_or_else(|| changed("nothing after"))??)
}

/// What the page tells its scripts. It has the visitor's IP address, so never log it.
pub fn conf(page: &str) -> Result<Value> {
    script_json(page, "window.xv.conf=")
}

/// What the page tells the player with this function.
fn player<'a>(page: &'a str, function: &str) -> Option<&'a str> {
    let (_, rest) = page.split_once(&format!("html5player.{function}('"))?;
    Some(rest.split_once('\'')?.0).filter(|value| !value.is_empty())
}

/// From names such as `video_360p.mp4`. The site also has `mp4_sd.mp4`, which is as small.
fn file_height(url: &str) -> u32 {
    let name = url.split('?').next().and_then(|url| url.rsplit('/').next()).unwrap_or_default();
    let height = name.strip_suffix("p.mp4").and_then(|name| name.rsplit('_').next()?.parse().ok());
    height.unwrap_or(360)
}

fn streams(page: &str) -> Vec<Stream> {
    let stream = |url: String, protocol, quality| Stream {
        url,
        protocol,
        quality,
        codec: None,
        headers: vec![],
    };
    // One playlist with every quality.
    let hls = player(page, "setVideoHLS").and_then(address);
    let mut streams: Vec<_> =
        hls.map(|url| stream(url, Protocol::Hls, Quality::Adaptive)).into_iter().collect();
    for function in ["setVideoUrlHigh", "setVideoUrlLow"] {
        let Some(url) = player(page, function).and_then(address) else { continue };
        // Newer videos have the same file twice.
        if streams.iter().all(|stream| stream.url != url) {
            let height = Quality::Height(file_height(&url));
            streams.push(stream(url, Protocol::File, height));
        }
    }
    streams
}

fn subtitles(page: &str) -> Vec<Subtitle> {
    let Some((_, rest)) = page.split_once("html5player.setSubtitles(") else { return vec![] };
    // First comes the language of the video.
    let list = rest.split_once(',').and_then(|(_, list)| {
        serde_json::Deserializer::from_str(list).into_iter::<Value>().next()?.ok()
    });
    let list = list.as_ref().and_then(Value::as_array).into_iter().flatten();
    let subtitle = |entry: &Value| {
        Some(Subtitle {
            url: entry["f"].as_str().and_then(address)?,
            language: entry["l"].as_str().map(Into::into),
            name: plain(&entry["n"]),
        })
    };
    list.filter_map(subtitle).collect()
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

/// When it was uploaded, which the page only has for search engines.
fn uploaded(page: ElementRef) -> Option<Timestamp> {
    let scripts = all(page, r#"script[type="application/ld+json"]"#).into_iter();
    let mut values =
        scripts.filter_map(|script| serde_json::from_str(&script.text().collect::<String>()).ok());
    values.find_map(|value: Value| date(value["uploadDate"].as_str()?))
}

/// Computed from the votes, because the site's own percentage was wrong for some.
fn rating(page: ElementRef) -> Option<u8> {
    let votes = |selector| count(&text(first(page, selector)?)?);
    let (good, bad) = (votes(".rating-good-nbr")?, votes(".rating-bad-nbr")?);
    good.checked_mul(100)?.checked_div(good.checked_add(bad)?)?.try_into().ok()
}

/// Whether the site's own category for AI is among those that it gives to advertisers. Nothing that
/// visitors see says it, and tags are words of the uploader.
fn is_ai(page: &str) -> bool {
    let categories = page.split_once(r#"window.wpn_categories = ""#);
    let categories = categories.and_then(|(_, rest)| rest.split('"').next());
    categories.is_some_and(|categories| categories.split(',').any(|category| category == "ai"))
}

pub fn video(id: String, html: &str, now: Timestamp) -> Result<Video> {
    let conf = conf(html)?;
    let (page_data, data) = (&conf["dyn"], &conf["data"]);
    let title = plain(&page_data["video_title"]).or_changed("no title")?;
    let streams = streams(html);
    let media = if streams.is_empty() {
        log::debug!("no streams on a page with {}", json_shape(data));
        Err(Error::SiteChanged("no streams".into()))
    } else {
        Ok(Media { streams, subtitles: subtitles(html), intro: None })
    };

    let page = Html::parse_document(html);
    let page = page.root_element();
    let uploader = data["uploader_url"].as_str().and_then(creator_id);
    let uploader = uploader.zip(first(page, ".main-uploader .name").and_then(text));
    let seconds = first(page, r#"meta[property="og:duration"]"#).and_then(|m| m.attr("content"));
    // Nice to have, so a change there should not stop the video.
    let related = script_json(html, "var video_related=").and_then(|list| list::videos(&list, now));
    let related = related.unwrap_or_else(|error| {
        log::debug!("no related videos: {error:?}");
        vec![]
    });
    let mut tags = Vec::new();
    for tag in all(page, ".video-tags-list a.is-keyword").into_iter().filter_map(text) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    let creators = all(page, ".video-tags-list .model a[href]").into_iter();
    let picture = |function| player(html, function).and_then(address);
    let item = VideoItem {
        // The wider one can be AVIF.
        thumbnail: picture("setThumbUrl169")
            .filter(|url| url.ends_with(".jpg"))
            .or_else(|| picture("setThumbUrl")),
        duration: seconds.and_then(|seconds| seconds.parse().ok()),
        height: first(page, ".page-title .video-hd-mark, .page-title .video-sd-mark")
            .and_then(text)
            .and_then(|text| list::height(&text)),
        views: first(page, "#v-views strong").and_then(text).and_then(|text| count(&text)),
        rating: rating(page),
        uploaded: uploaded(page),
        creator: uploader.map(|(id, name)| CreatorItem { id, name, avatar: None, ai: false }),
        ai: is_ai(html),
        ..VideoItem::new(&id, title)
    };
    // With the title in it, as the site does.
    let url = player(html, "setVideoURL").filter(|url| list::video_id(url).as_ref() == Some(&id));
    Ok(Video {
        url: url.map_or_else(|| video_url(&id), |url| Ok(format!("{SITE}{url}")))?,
        item,
        // The site has none. What it tells search engines is the title again.
        description: None,
        performers: creators.filter_map(list::creator).collect(),
        tags,
        related,
        liked: None,
        view_ticket: None,
        niches: vec![],
        media,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../tests/video.html");
    const ID: &str = "uabcdef1234";

    fn read(page: &str) -> Result<Video> {
        video(ID.into(), page, 1_800_000_000)
    }

    #[test]
    fn reads_a_video() {
        let video = read(PAGE).unwrap();
        assert_eq!(video.url, "https://www.xvideos.com/video.uabcdef1234/sample_title_7");
        let item = video.item;
        assert_eq!(item.title, "Sample & Video. Title 7");
        assert_eq!((item.duration, item.height), (Some(721), Some(1080)));
        assert_eq!((item.views, item.rating), (Some(7_000_000), Some(90)));
        assert_eq!(item.uploaded, Some(1_730_592_000));
        assert!(item.thumbnail.unwrap().ends_with("xv_29_p.jpg"));
        let creator = item.creator.unwrap();
        assert_eq!(creator.id, "channels/sample_channel_1");
        assert_eq!(creator.name, "Sample Channel 1");
        let performers: Vec<_> = video.performers.iter().map(|who| who.id.as_str()).collect();
        assert_eq!(performers, ["pornstars/sample_name_1", "models/sample-name-2"]);
        assert_eq!(video.performers[0].name, "Sample Name 1");
        assert_eq!(video.tags, ["sample", "massage"]);
        assert_eq!(video.related[0].title, "Sample & Title 5 [long]");
        assert_eq!(video.related[1].height, Some(1440));
    }

    #[test]
    fn finds_the_streams() {
        let media = read(PAGE).unwrap().media.unwrap();
        let kinds: Vec<_> = media.streams.iter().map(|s| (s.protocol, s.quality)).collect();
        assert_eq!(
            kinds,
            [
                (Protocol::Hls, Quality::Adaptive),
                (Protocol::File, Quality::Height(360)),
                (Protocol::File, Quality::Height(240)),
            ]
        );
        assert_eq!(media.subtitles.len(), 1);
        assert_eq!(media.subtitles[0].name.as_deref(), Some("Danish"));
        assert!(media.subtitles[0].url.contains("/subtitle_da.vtt?"));

        // Newer videos have one small file.
        let same =
            PAGE.replace("video_240p.mp4", "mp4_sd.mp4").replace("video_360p.mp4", "mp4_sd.mp4");
        assert_eq!(read(&same).unwrap().media.unwrap().streams.len(), 2);
        let none = read(&PAGE.replace("html5player.setVideo", "x")).unwrap();
        assert!(matches!(none.media, Err(Error::SiteChanged(_))));
    }

    #[test]
    fn knows_what_was_made_with_ai() {
        // It has the category `trans_ai`, which also was on videos that aren't about that.
        assert!(!read(PAGE).unwrap().item.ai);
        assert!(read(&PAGE.replace("amateur,trans_ai", "ai,trans_ai")).unwrap().item.ai);
        // What the uploader wrote doesn't count.
        assert!(!read(&PAGE.replace(">massage</a>", ">ai</a>")).unwrap().item.ai);
    }

    #[test]
    fn works_without_the_extras() {
        let page = PAGE.replace("var video_related=", "var other=").replace("ld+json", "json");
        let video = read(&page).unwrap();
        assert!(video.related.is_empty() && video.item.uploaded.is_none());
        assert!(matches!(read("<html>"), Err(Error::SiteChanged(_))));
    }
}
