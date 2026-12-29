use curiosa_plugin::*;
use serde_json::Value;

use crate::list::{self, creator, number, text};
use crate::scramble::unscramble;
use crate::{SITE, send};

/// The streams, and how many addresses could not be read.
fn streams(sources: &Value) -> (Vec<Stream>, usize) {
    let mut streams: Vec<Stream> = Vec::new();
    let mut unreadable = 0;
    let mut add = |height: Option<u32>, item: &Value| {
        for text in ["url", "fallback"].iter().filter_map(|key| item[key].as_str()) {
            let Some(url) = unscramble(text) else {
                unreadable += 1;
                continue;
            };
            if streams.iter().any(|stream| stream.url == url) {
                continue;
            }
            let path = url.split('?').next().unwrap_or(&url);
            streams.push(Stream {
                protocol: if path.contains(".m3u8") { Protocol::Hls } else { Protocol::File },
                quality: height.map_or(Quality::Adaptive, Quality::Height),
                codec: [(".av1.", Codec::Av1), (".h265.", Codec::H265), (".h264.", Codec::H264)]
                    .into_iter()
                    .find_map(|(name, codec)| path.contains(name).then_some(codec)),
                headers: vec![Header { name: "Referer".into(), value: format!("{SITE}/") }],
                url,
            });
        }
    };

    let hls = &sources["hls"];
    add(None, hls);
    // One of these per codec.
    for item in hls.as_object().into_iter().flat_map(|hls| hls.values()) {
        add(None, item);
    }
    for items in sources["standard"].as_object().into_iter().flat_map(|files| files.values()) {
        for item in items.as_array().into_iter().flatten() {
            // Such as `720p`.
            let quality = item["quality"].as_str().or(item["label"].as_str()).unwrap_or_default();
            if let Ok(height) = quality.trim_end_matches('p').parse() {
                add(Some(height), item);
            }
        }
    }
    (streams, unreadable)
}

/// The streams, or why there are none.
fn media(page: &Value, blocked: bool) -> Result<Media> {
    let (streams, unreadable) = streams(&page["xplayerSettings"]["sources"]);
    if !streams.is_empty() {
        Ok(Media { streams, subtitles: vec![], intro: None })
    } else if blocked {
        Err(Error::Blocked(Block::Region))
    } else if unreadable > 0 {
        Err(Error::SiteChanged("the addresses are scrambled in a new way".into()))
    } else {
        Err(Error::SiteChanged("no streams".into()))
    }
}

fn tags(labels: &[Value]) -> Vec<String> {
    let tags = labels.iter().filter(|label| label["isCategory"] == true || label["isTag"] == true);
    tags.filter_map(|tag| Some(text(&tag["name"])?.to_lowercase())).collect()
}

fn performers<'a>(labels: impl IntoIterator<Item = &'a Value>) -> Vec<CreatorItem> {
    let people = labels
        .into_iter()
        .filter(|label| label["isPornstar"] == true || label["isCreator"] == true);
    people
        .filter_map(|person| creator(&person["url"], &person["name"], &person["thumbUrl"]))
        .collect()
}

/// A short, whose page is built in another way.
fn short(id: String, url: String, page: &Value) -> Result<Video> {
    let short = &page["layoutPage"]["momentProps"];
    let labels = short["tags"].as_array().map(Vec::as_slice).unwrap_or_default();
    let uploader = labels.iter().filter(|label| label["isUploader"] == true);
    let publisher = &short["commentsTarget"]["publisher"];
    let related = &page["layoutPage"]["relatedVideosProps"]["videoTabInitialData"];
    Ok(Video {
        item: VideoItem {
            thumbnail: text(&short["thumbUrl"]).or_else(|| text(&short["posterUrl"])),
            duration: number(&short["duration"]),
            views: short["views"].as_u64(),
            rating: number(&short["ratingModel"]["value"]),
            uploaded: short["created"].as_u64(),
            creator: list::landing(&short["landing"])
                .or_else(|| performers(uploader).into_iter().next())
                .or_else(|| creator(&publisher["pageUrl"], &publisher["name"], &Value::Null)),
            ai: short["isAiGenerated"] == true,
            ..VideoItem::new(id, text(&short["title"]).or_changed("no title of a short")?)
        },
        url,
        description: None,
        // Nobody has looked at how the site likes shorts, so there is no button for it.
        liked: None,
        view_ticket: None,
        niches: vec![],
        performers: performers(labels),
        tags: tags(labels),
        related: list::videos(&related["videoListProps"]["videoThumbProps"]).unwrap_or_default(),
        media: media(page, short["isGeoBlocked"] == true),
    })
}

/// `page` is what the page has in `window.initials`.
pub fn video(id: String, url: String, page: &Value) -> Result<Video> {
    if page["layoutPage"]["momentProps"].is_object() {
        return short(id, url, page);
    }
    let (entity, model) = (&page["videoEntity"], &page["videoModel"]);
    let title = text(&entity["title"]).or_else(|| text(&model["title"])).or_changed("no title")?;
    let labels = page["videoTagsComponent"]["tags"].as_array().map(Vec::as_slice);
    let labels = labels.unwrap_or_default();
    // The site's own category, and not a word that the uploader chose.
    let ai = labels.iter().any(|label| label["slug"] == "ai" && label["isCategory"] == true);
    let related = &page["relatedVideosComponent"]["videoTabInitialData"]["videoListProps"];
    let author = &model["author"];
    Ok(Video {
        item: VideoItem {
            thumbnail: text(&model["thumbURL"]).or_else(|| text(&entity["thumbBig"])),
            preview: text(&model["trailerURL"]),
            duration: number(&entity["duration"]),
            height: text(&entity["maxResolution"])
                .and_then(|height| height.trim_end_matches('p').parse().ok()),
            views: entity["views"].as_u64(),
            rating: number(&entity["rating"]["value"]),
            uploaded: model["created"].as_u64(),
            creator: list::landing(&model["landing"])
                .or_else(|| creator(&author["pageURL"], &author["name"], &Value::Null)),
            ai,
            ..VideoItem::new(id, title)
        },
        url,
        description: text(&entity["description"]),
        liked: send::liked(page),
        view_ticket: None,
        niches: vec![],
        performers: performers(labels),
        tags: tags(labels),
        // Nice to have, so a change there should not stop the video.
        related: list::videos(&related["videoThumbProps"]).unwrap_or_default(),
        media: media(page, entity["isGeoBlocked"] == true),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_video() {
        let page = serde_json::from_str(include_str!("../tests/video.json")).unwrap();
        let video = video("1".into(), "u".into(), &page).unwrap();
        let item = video.item;
        assert_eq!((item.title.as_str(), item.duration), ("Sample Video Title 1", Some(725)));
        assert_eq!((item.height, item.views, item.rating), (Some(1080), Some(9_398_348), Some(97)));
        assert_eq!(item.creator.unwrap().id, "gay/creators/sample-creator-1");
        assert_eq!(video.performers[0].name, "Sample Name 1");
        assert_eq!(video.tags, ["amateur", "real homemade"]);
        assert_eq!(video.related.len(), 1);
        let streams = video.media.unwrap().streams;
        let file = streams.iter().find(|stream| stream.protocol == Protocol::File).unwrap();
        assert_eq!(file.quality, Quality::Height(720));
        assert!(file.url.ends_with("/012/345/678/720p.h264.mp4"), "{}", file.url);
        assert!(streams.iter().any(|stream| stream.quality == Quality::Adaptive
            && stream.codec == Some(Codec::Av1)
            && stream.protocol == Protocol::Hls));
    }

    #[test]
    fn reads_a_short() {
        let site = "https://xhamster.com";
        let person = json!({
            "name": "Sample Name 1", "url": format!("{site}/creators/sample-creator-1"),
            "isUploader": true, "isCreator": true, "thumbUrl": null,
        });
        let page = json!({
            "layoutPage": {
                "momentProps": {
                    "title": "Sample Short", "duration": 21, "views": 5, "created": 9,
                    "landing": null, "ratingModel": { "value": 90, "isMoment": true },
                    "tags": [person, { "name": "Amateur", "isCategory": true }],
                },
                "relatedVideosProps": { "videoTabInitialData": { "videoListProps": {
                    "videoThumbProps": [{ "pageURL": format!("{site}/shorts/b-xh2"), "title": "B" }],
                } } },
            },
            "xplayerSettings": { "sources": { "standard": { "h264": [
                { "url": "https://video.example/a.h264.mp4", "quality": "720p" },
            ] } } },
        });
        let video = video("a-xh1".into(), "u".into(), &page).unwrap();
        let item = video.item;
        assert_eq!((item.title.as_str(), item.duration), ("Sample Short", Some(21)));
        assert_eq!((item.views, item.rating, item.uploaded), (Some(5), Some(90), Some(9)));
        assert_eq!(item.creator.unwrap().id, "creators/sample-creator-1");
        assert_eq!((video.performers.len(), video.tags), (1, vec!["amateur".into()]));
        assert_eq!(video.related[0].id, "b-xh2");
        assert_eq!(video.media.unwrap().streams.len(), 1);
    }

    #[test]
    fn knows_the_category_for_ai() {
        let ai = |tag: Value| {
            let page = json!({
                "videoModel": { "title": "A" }, "videoTagsComponent": { "tags": [tag] },
            });
            video("1".into(), "u".into(), &page).unwrap().item.ai
        };
        assert!(ai(json!({ "name": "AI", "slug": "ai", "isCategory": true })));
        assert!(!ai(json!({ "name": "AI", "slug": "ai", "isCategory": false, "isTag": true })));
        assert!(!ai(json!({ "name": "Amateur", "slug": "amateur", "isCategory": true })));
    }

    #[test]
    fn reads_streams() {
        let page = json!({
            "videoModel": { "title": "A" },
            "xplayerSettings": { "sources": {
                "hls": {
                    "av1": { "url": "https://x/_TPL_.av1.mp4.m3u8", "fallback": "https://y/_TPL_.av1.mp4.m3u8" },
                    "h264": { "url": "https://x/_TPL_.h264.mp4.m3u8" },
                },
                "standard": { "h264": [
                    { "quality": "720p", "url": "https://x/720p.h264.mp4", "fallback": "https://x/720p.h264.mp4" },
                    { "quality": "auto", "url": "https://x/auto" },
                ] },
            } },
        });
        let video = video("1".into(), "u".into(), &page).unwrap();
        let streams = video.media.unwrap().streams;
        let kinds: Vec<_> =
            streams.iter().map(|s| (s.protocol, s.quality, s.codec.unwrap())).collect();
        assert_eq!(
            kinds,
            [
                (Protocol::Hls, Quality::Adaptive, Codec::Av1),
                (Protocol::Hls, Quality::Adaptive, Codec::Av1),
                (Protocol::Hls, Quality::Adaptive, Codec::H264),
                (Protocol::File, Quality::Height(720), Codec::H264),
            ]
        );
    }

    #[test]
    fn says_when_the_scrambling_changed() {
        let page = json!({
            "videoModel": { "title": "A" },
            "xplayerSettings": { "sources": { "hls": { "url": "AAAAAAAAAAAAAAAA" } } },
        });
        let media = video("1".into(), "u".into(), &page).unwrap().media;
        assert!(matches!(media, Err(Error::SiteChanged(reason)) if reason.contains("scrambled")));
    }
}
