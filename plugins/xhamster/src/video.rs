use curiosa_plugin::*;
use serde_json::Value;

use crate::SITE;
use crate::list::{self, creator, number, text};
use crate::scramble::unscramble;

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

/// `page` is what the page has in `window.initials`.
pub fn video(id: String, url: String, page: &Value) -> Result<Video> {
    let (entity, model) = (&page["videoEntity"], &page["videoModel"]);
    let title = text(&entity["title"]).or_else(|| text(&model["title"])).or_changed("no title")?;
    let (streams, unreadable) = streams(&page["xplayerSettings"]["sources"]);
    let media = if !streams.is_empty() {
        Ok(Media { streams, subtitles: vec![] })
    } else if entity["isGeoBlocked"] == true {
        Err(Error::Blocked(Block::Region))
    } else if unreadable > 0 {
        Err(Error::SiteChanged("the addresses are scrambled in a new way".into()))
    } else {
        Err(Error::SiteChanged("no streams".into()))
    };

    let labels = page["videoTagsComponent"]["tags"].as_array().map(Vec::as_slice);
    let labels = labels.unwrap_or_default();
    let is = |label: &Value, kinds: &[&str]| kinds.iter().any(|kind| label[*kind] == true);
    let tags = labels.iter().filter(|label| is(label, &["isCategory", "isTag"]));
    let performers = labels.iter().filter(|label| is(label, &["isPornstar", "isCreator"]));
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
            ..VideoItem::new(id, title)
        },
        url,
        description: text(&entity["description"]),
        performers: performers
            .filter_map(|person| creator(&person["url"], &person["name"], &person["thumbUrl"]))
            .collect(),
        tags: tags.filter_map(|tag| Some(text(&tag["name"])?.to_lowercase())).collect(),
        // Nice to have, so a change there should not stop the video.
        related: list::videos(&related["videoThumbProps"]).unwrap_or_default(),
        media,
    })
}

/// The first page of them. Replies are in the same list.
pub fn comments(page: &Value) -> Result<Vec<Comment>> {
    let Some(items) = page["commentsComponent"]["commentsList"]["items"].as_array() else {
        let threads = &page["commentsThreadsComponent"];
        return if page["videoEntity"]["isCommentsDisabled"] == true || threads["total"] == 0 {
            Ok(vec![])
        } else if threads.is_object() {
            // A newer kind of page, which loads them later. How is not known yet.
            Err(Error::Unsupported)
        } else {
            Err(Error::SiteChanged("no comments".into()))
        };
    };
    let read = |item: &Value| {
        Some(Comment {
            id: text(&item["id"])?,
            parent: text(&item["replyToId"]),
            author: text(&item["author"]["name"]).unwrap_or_default(),
            text: text(&item["text"])?,
            posted: item["created"].as_u64(),
            likes: item["likes"].as_i64().and_then(|likes| likes.try_into().ok()),
        })
    };
    Ok(items.iter().filter_map(read).collect())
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

        let comments = comments(&page).unwrap();
        assert_eq!((comments[0].author.as_str(), comments[0].likes), ("Sample User 2", Some(5)));
        assert_eq!(comments[1].parent.as_ref(), Some(&comments[0].id));
    }

    #[test]
    fn says_when_comments_cannot_be_read() {
        let page = |total: u32| json!({ "commentsThreadsComponent": { "total": total } });
        assert_eq!(comments(&page(0)), Ok(vec![]));
        assert_eq!(comments(&page(2)), Err(Error::Unsupported));
        assert!(matches!(comments(&json!({})), Err(Error::SiteChanged(_))));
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
