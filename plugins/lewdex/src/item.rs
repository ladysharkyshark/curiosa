//! Turns the server's JSON into Curiosa's types. `docs/api.md` in Lewdex describes it.

use std::collections::HashSet;

use curiosa_plugin::*;
use serde_json::Value;

use crate::address::{self, Creator, Kind};

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(Into::into)
}

fn texts(value: &Value) -> impl Iterator<Item = String> {
    value.as_array().into_iter().flatten().filter_map(text)
}

/// Whole seconds.
fn seconds(value: &Value) -> Option<u32> {
    // Too large numbers become the largest one.
    value.as_f64().filter(|seconds| *seconds > 0.0).map(|seconds| seconds.round() as u32)
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64()?.try_into().ok()
}

/// The answer has paths, such as `/thumb/films/a.mp4`.
fn url(server: &str, value: &Value) -> Option<String> {
    let path = value.as_str().filter(|path| path.starts_with('/'))?;
    Some(format!("{server}{path}"))
}

fn creators(names: &Value, kind: Kind) -> impl Iterator<Item = CreatorItem> {
    texts(names).map(move |name| {
        let creator = Creator { kind, name };
        CreatorItem { id: creator.id(), name: creator.name, avatar: None, ai: false }
    })
}

/// One row, or nothing if it is a photo.
pub fn row(server: &str, item: &Value) -> Result<Option<VideoItem>> {
    match item["type"].as_str().or_changed("an item without a type")? {
        "video" => {}
        _ => return Ok(None),
    }
    let path = text(&item["path"]).or_changed("a video without a path")?;
    let id = text(&item["id"]).filter(|id| address::is_servers(id)).unwrap_or(path);
    let title = text(&item["title"]).or_changed("a video without a title")?;
    let added = item["added"].as_str().and_then(|time| time.parse::<jiff::Timestamp>().ok());
    // As on other sites, where a studio is the channel. Amateurs have none.
    let mut creators = creators(&item["studios"], Kind::Studio)
        .chain(creators(&item["performers"], Kind::Performer));
    let watched = item["watched"] == true;
    let position = seconds(&item["position"]);
    Ok(Some(VideoItem {
        thumbnail: url(server, &item["thumb"]),
        animation: url(server, &item["preview"]),
        duration: seconds(&item["duration"]),
        // Otherwise an upright 1080p video would look like a better one.
        height: number(&item["height"]).map(|h| number(&item["width"]).map_or(h, |w| w.min(h))),
        uploaded: added.and_then(|time| time.as_second().try_into().ok()),
        creator: creators.next(),
        watched: (watched || position.is_some()).then_some(Watched { position, finished: watched }),
        ..VideoItem::new(id, title)
    }))
}

/// The videos of a list, without its photos.
pub fn rows(server: &str, list: &Value) -> Result<Vec<VideoItem>> {
    let list = list.as_array().or_changed("no list")?;
    let rows = list.iter().filter_map(|item| row(server, item).transpose());
    let mut rows = rows.collect::<Result<Vec<_>>>()?;
    // Copies of a file can have the same ID, and the app would mix them up.
    let mut seen = HashSet::new();
    rows.retain(|row| seen.insert(row.id.clone()));
    Ok(rows)
}

fn codec(name: &str) -> Option<Codec> {
    match name {
        "H.264" => Some(Codec::H264),
        "H.265" | "HEVC" => Some(Codec::H265),
        "VP9" => Some(Codec::Vp9),
        "AV1" => Some(Codec::Av1),
        _ => None,
    }
}

/// `id` is what the app asked for, which can be the path although there is an ID by now.
pub fn video(id: String, server: &str, page: &Value) -> Result<Video> {
    let item = VideoItem { id, ..row(server, page)?.ok_or(Error::NotFound)? };
    let path = text(&page["path"]).or_changed("a video without a path")?;
    let file = url(server, &page["file"]).or_changed("no address of the file")?;
    let mut streams = page["streams"].as_array().into_iter().flatten();
    let picture = streams.find(|stream| stream["kind"] == "video");
    let codec = picture.and_then(|stream| codec(stream["codec"].as_str()?));
    let stream = Stream {
        url: file,
        protocol: Protocol::File,
        // Unknown until the server has read a new file.
        quality: Quality::Height(item.height.unwrap_or(0)),
        codec,
        headers: vec![],
    };
    Ok(Video {
        url: format!("{server}/view/{}", address::file(&path)?),
        description: text(&page["description"]),
        performers: creators(&page["performers"], Kind::Performer).collect(),
        tags: texts(&page["tags"]).collect(),
        view_ticket: None,
        liked: Some(page["rating"]["vote"] == "like"),
        niches: vec![],
        // Not worth losing the video for.
        related: rows(server, &page["related"]).unwrap_or_default(),
        media: Ok(Media { streams: vec![stream], subtitles: vec![], intro: None }),
        item,
    })
}
