//! Turns the JSON of the site's API into Curiosa's types.

use curiosa_plugin::*;
use serde_json::Value;

use crate::{SITE, is_id, is_name};

pub fn text(value: &Value) -> Option<String> {
    let words: Vec<_> = value.as_str()?.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64()?.try_into().ok().filter(|number| *number > 0)
}

fn creator(name: &Value) -> Option<CreatorItem> {
    let name = name.as_str().filter(|name| is_name(name))?;
    Some(CreatorItem { id: name.into(), name: name.into(), avatar: None, ai: false })
}

/// The site has no titles, so this uses what else it says about a video.
fn title(gif: &Value) -> Option<String> {
    let tags = gif["tags"].as_array().into_iter().flatten().filter_map(text).take(3);
    let tags = tags.collect::<Vec<_>>().join(", ");
    text(&gif["description"])
        .or_else(|| (!tags.is_empty()).then_some(tags))
        .or_else(|| text(&gif["userName"]))
}

/// One video, or nothing if it is a picture or can't be read.
fn row(gif: &Value) -> Option<VideoItem> {
    // Pictures have 2.
    if gif["type"].as_u64().is_some_and(|kind| kind != 1) {
        return None;
    }
    let id = gif["id"].as_str().filter(|id| is_id(id))?;
    let seconds = gif["duration"].as_f64().filter(|seconds| *seconds > 0.0);
    Some(VideoItem {
        thumbnail: text(&gif["urls"]["poster"]).or_else(|| text(&gif["urls"]["thumbnail"])),
        // At least one, because 0 would look as if it had none.
        duration: seconds.map(|seconds| (seconds.round() as u32).max(1)),
        // The shorter side, or else an upright video would look like a better one.
        height: number(&gif["height"]).zip(number(&gif["width"])).map(|(h, w)| h.min(w)),
        views: gif["views"].as_u64(),
        uploaded: gif["createDate"].as_u64().filter(|created| *created <= now()),
        creator: creator(&gif["userName"]),
        ..VideoItem::new(id, title(gif)?)
    })
}

fn media(gif: &Value) -> Result<Media> {
    let urls = &gif["urls"];
    let url =
        text(&urls["hd"]).or_else(|| text(&urls["sd"])).or_changed("no address of the file")?;
    let height = number(&gif["height"]).zip(number(&gif["width"])).map(|(h, w)| h.min(w));
    let stream = Stream {
        url,
        protocol: Protocol::File,
        quality: Quality::Height(height.unwrap_or(0)),
        codec: Some(Codec::H264),
        headers: vec![],
    };
    Ok(Media { streams: vec![stream], subtitles: vec![], intro: None })
}

fn is_horizontal(gif: &Value) -> bool {
    number(&gif["width"]).zip(number(&gif["height"])).is_some_and(|(width, height)| width > height)
}

/// What is in a list, without the adverts, which are in lists of their own.
fn read<T>(page: &Value, row: impl Fn(&Value) -> Option<T>) -> Result<Vec<T>> {
    let gifs = page["gifs"].as_array().or_changed("no list of videos")?;
    let rows: Vec<T> = gifs.iter().filter_map(row).collect();
    if rows.is_empty() && !gifs.is_empty() {
        log::debug!("can't use any video of this list: {}", json_shape(page));
    }
    Ok(rows)
}

/// Whether another page follows this one.
pub fn has_more(page: &Value, number: u32) -> bool {
    page["pages"].as_u64().is_some_and(|pages| u64::from(number) < pages)
}

pub fn videos(page: &Value) -> Result<Vec<VideoItem>> {
    read(page, row)
}

/// The site can't leave out horizontal videos itself, and they would be tiny between the others.
pub fn shorts(page: &Value) -> Result<Vec<Short>> {
    read(page, |gif| {
        let item = row(gif).filter(|_| !is_horizontal(gif))?;
        Some(Short {
            url: url(&item.id),
            media: media(gif).ok(),
            niches: niches_of(gif, page),
            liked: None,
            view_ticket: None,
            item,
        })
    })
}

fn url(id: &str) -> String {
    format!("{SITE}/watch/{id}")
}

pub fn video(id: String, page: &Value) -> Result<Video> {
    let gif = &page["gif"];
    if !gif.is_object() {
        return Err(Error::SiteChanged(format!("no video in {}", json_shape(page))));
    }
    let mut item = VideoItem { id, ..row(gif).or_changed("can't read the video")? };
    if let Some(creator) = &mut item.creator {
        creator.avatar = text(&page["user"]["profileImageUrl"]);
    }
    let mut tags: Vec<String> = Vec::new();
    for tag in gif["tags"].as_array().into_iter().flatten().filter_map(text) {
        let tag = tag.to_lowercase();
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    Ok(Video {
        url: url(&item.id),
        // Otherwise it would be there twice.
        description: None,
        performers: vec![],
        tags,
        liked: None,
        view_ticket: None,
        niches: niches_of(gif, page),
        related: vec![],
        media: media(gif),
        item,
    })
}

/// The niches of a video. It only has their IDs, and the rest is beside the videos of a page.
fn niches_of(gif: &Value, page: &Value) -> Vec<Niche> {
    let ids = gif["niches"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let known = page["niches"].as_array().map(Vec::as_slice).unwrap_or_default();
    ids.filter_map(|id| known.iter().find(|niche| niche["id"] == id).and_then(niche)).collect()
}

fn niche(niche: &Value) -> Option<Niche> {
    let id = niche["id"].as_str().filter(|id| is_name(id))?;
    Some(Niche {
        name: text(&niche["name"])?,
        id: id.into(),
        description: text(&niche["description"]),
        picture: text(&niche["thumbnail"]),
        members: niche["subscribers"].as_u64(),
        videos: niche["gifs"].as_u64(),
    })
}

pub fn niches(page: &Value) -> Result<Vec<Niche>> {
    let niches = page["niches"].as_array().or_changed("no list of niches")?;
    let rows: Vec<_> = niches.iter().filter_map(niche).collect();
    if rows.is_empty() && !niches.is_empty() {
        return Err(Error::SiteChanged(format!("no niche in {}", json_shape(page))));
    }
    Ok(rows)
}

pub fn niche_page(id: String, page: &Value) -> Result<Niche> {
    let about = page.get("niche").unwrap_or(page);
    // The site can know it by another ID now.
    Ok(Niche { id, ..niche(about).or_changed("can't read the niche")? })
}

/// The creators that someone follows.
pub fn followed(page: &Value) -> Result<Vec<CreatorItem>> {
    let users = page["items"].as_array().or_changed("no list of creators")?;
    let rows: Vec<_> = users.iter().filter_map(profile).collect();
    if rows.is_empty() && !users.is_empty() {
        return Err(Error::SiteChanged(format!("no creator in {}", json_shape(page))));
    }
    Ok(rows)
}

fn profile(user: &Value) -> Option<CreatorItem> {
    let item = creator(&user["username"])?;
    Some(CreatorItem {
        name: text(&user["name"]).unwrap_or(item.name),
        avatar: text(&user["profileImageUrl"]),
        ..item
    })
}

/// `page` is a list of their videos, which also has who made them.
pub fn about(id: String, page: &Value) -> Result<Creator> {
    page["gifs"].as_array().or_changed("no list of videos")?;
    let mut users = page["users"].as_array().into_iter().flatten();
    let user = users
        .find(|user| user["username"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(&id)));
    let user = user.unwrap_or(&Value::Null);
    Ok(Creator {
        url: format!("{SITE}/users/{id}"),
        item: CreatorItem {
            name: text(&user["name"]).unwrap_or_else(|| id.clone()),
            avatar: text(&user["profileImageUrl"]),
            id,
            ai: false,
        },
        description: text(&user["description"]),
        videos: number(&user["publishedGifs"]),
        subscribers: user["followers"].as_u64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn gif(id: &str, (width, height): (u32, u32)) -> Value {
        let urls = json!({ "hd": "https://media.redgifs.com/A.mp4", "poster": "https://p" });
        json!({ "id": id, "type": 1, "width": width, "height": height, "urls": urls, "tags": ["A"] })
    }

    #[test]
    fn leaves_out_horizontal_videos_and_pictures() {
        let mut picture = gif("picture", (1080, 1920));
        picture["type"] = 2.into();
        let gifs = [
            gif("upright", (1080, 1920)),
            gif("wide", (1920, 1080)),
            gif("square", (1080, 1080)),
            picture,
        ];
        let page = json!({ "gifs": gifs });
        let ids: Vec<_> = shorts(&page).unwrap().into_iter().map(|short| short.item.id).collect();
        assert_eq!(ids, ["upright", "square"]);
        // A creator has all of theirs.
        assert_eq!(videos(&page).unwrap().len(), 3);
    }

    #[test]
    fn finds_a_title() {
        let title = |gif: Value| title(&gif);
        let all = json!({ "description": "A\n b", "tags": ["C"], "userName": "d" });
        assert_eq!(title(all).as_deref(), Some("A b"));
        let tags = json!({ "description": null, "tags": ["A", "B", "C", "D"], "userName": "e" });
        assert_eq!(title(tags).as_deref(), Some("A, B, C"));
        assert_eq!(title(json!({ "tags": [], "userName": "a" })).as_deref(), Some("a"));
        assert_eq!(title(json!({})), None);
    }
}
