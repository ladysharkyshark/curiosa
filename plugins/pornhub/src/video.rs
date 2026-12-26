use curiosa_plugin::*;
use serde_json::Value;

use crate::SITE;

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

fn streams(definitions: &Value) -> Vec<Stream> {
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

/// `files` is the answer from [`files_url`], or empty.
pub fn video(id: String, url: String, settings: &Value, files: &str) -> Result<Video> {
    let title = text(&settings["video_title"]).or_changed("no title")?;
    let mut streams = streams(&settings["mediaDefinitions"]);
    if let Ok(files) = serde_json::from_str(files) {
        streams.extend(self::streams(&files));
    }
    let height = streams.iter().filter_map(|stream| match stream.quality {
        Quality::Height(height) => Some(height),
        Quality::Adaptive => None,
    });
    let item = VideoItem {
        thumbnail: text(&settings["image_url"]),
        duration: number(&settings["video_duration"]),
        height: height.max(),
        ..VideoItem::new(id, title)
    };
    let subtitle = text(&settings["closedCaptionsFile"]);
    let subtitles = subtitle.map(|url| Subtitle { url, language: None, name: None });
    let media = if streams.is_empty() {
        Err(Error::SiteChanged("no streams".into()))
    } else {
        Ok(Media { streams, subtitles: subtitles.into_iter().collect() })
    };
    Ok(Video {
        item,
        url,
        description: None,
        performers: vec![],
        tags: vec![],
        related: vec![],
        media,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<script>var flashvars_12 = {"video_title":"A };","video_duration":"61",
        "closedCaptionsFile":"","mediaDefinitions":[
        {"quality":"720","videoUrl":"https:\/\/x\/720.m3u8?a"},
        {"quality":[1080,720],"videoUrl":"https:\/\/x\/master.m3u8"},
        {"quality":"240","videoUrl":""},
        {"quality":[],"videoUrl":"https:\/\/www.pornhub.com\/video\/get_media?s=1"}]}; var a = 1;"#;

    #[test]
    fn reads_the_player_settings() {
        let settings = settings(PAGE).unwrap();
        assert_eq!(files_url(&settings), Some("https://www.pornhub.com/video/get_media?s=1"));
        let files = r#"[{"quality":"1080","videoUrl":"https:\/\/x\/1080.mp4?a"}]"#;
        let video = video("1".into(), "u".into(), &settings, files).unwrap();
        assert_eq!((video.item.title.as_str(), video.item.duration), ("A };", Some(61)));
        assert_eq!(video.item.height, Some(1080));
        let streams = video.media.unwrap().streams;
        let kinds: Vec<_> = streams.iter().map(|s| (s.protocol, s.quality)).collect();
        assert_eq!(
            kinds,
            [
                (Protocol::Hls, Quality::Height(720)),
                (Protocol::Hls, Quality::Adaptive),
                (Protocol::File, Quality::Height(1080)),
            ]
        );
    }

    #[test]
    fn notices_a_changed_page() {
        assert!(matches!(settings("<html>"), Err(Error::SiteChanged(_))));
        assert!(matches!(settings("var flashvars_1 = oops"), Err(Error::SiteChanged(_))));
    }
}
