use curiosa_plugin::*;
use serde_json::Value;

use crate::SITE;
use crate::scramble::unscramble;

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(Into::into)
}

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
    let model = &page["videoModel"];
    let title = text(&model["title"]).or_changed("no title")?;
    let (streams, unreadable) = streams(&page["xplayerSettings"]["sources"]);
    let media = if !streams.is_empty() {
        Ok(Media { streams, subtitles: vec![] })
    } else if unreadable > 0 {
        Err(Error::SiteChanged("the addresses are scrambled in a new way".into()))
    } else {
        Err(Error::SiteChanged("no streams".into()))
    };
    Ok(Video {
        item: VideoItem {
            thumbnail: text(&model["thumbURL"]),
            duration: model["duration"].as_u64().and_then(|seconds| seconds.try_into().ok()),
            ..VideoItem::new(id, title)
        },
        url,
        description: text(&model["description"]),
        performers: vec![],
        tags: vec![],
        related: vec![],
        media,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_streams() {
        let page = json!({
            "videoModel": { "title": "A", "duration": 61 },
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
        assert_eq!(video.item.duration, Some(61));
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
