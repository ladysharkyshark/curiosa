//! The site's short vertical videos, which it calls Shorties.

use std::collections::HashSet;

use curiosa_plugin::*;
use scraper::Html;
use serde_json::Value;

use crate::{SITE, is_id, list, page, send, video};

/// How long they may be.
#[derive(Choice, Clone, Copy, Debug, Default, PartialEq)]
pub enum Longest {
    #[default]
    #[choice(name = "Any length")]
    Any,
    #[choice(name = "1 minute")]
    Minutes1,
    #[choice(name = "2 minutes")]
    Minutes2,
    #[choice(name = "3 minutes")]
    Minutes3,
    #[choice(name = "5 minutes")]
    Minutes5,
}

impl Longest {
    /// Whether this one is short enough, or nobody knows.
    fn allows(self, short: &Short) -> bool {
        let minutes = match self {
            Self::Any => return true,
            Self::Minutes1 => 1,
            Self::Minutes2 => 2,
            Self::Minutes3 => 3,
            Self::Minutes5 => 5,
        };
        short.item.duration.is_none_or(|seconds| seconds <= minutes * 60)
    }
}

/// Where a section goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    seed: Option<u64>,
    offset: u64,
}

impl Place {
    /// Where it goes on after this answer. The first one after the site's page often has the same offset
    /// again, but there still are other videos.
    fn next(self, answer: &Value) -> Option<Self> {
        let offset = answer["offset"].as_u64().filter(|offset| *offset >= self.offset)?;
        let seed = answer["seed"].as_u64().or(self.seed);
        (answer["isEmpty"] != true).then_some(Self { seed, offset })
    }
}

/// The two sections of the site.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Places {
    straight: Option<Place>,
    gay: Option<Place>,
    /// How many pages came before. Without it, the next page could look like the same one again, because
    /// the site may give other videos at the same place.
    page: u32,
}

impl Places {
    /// Such as `12.5_-.10_1`: seed and offset of each, or `x` for one that has ended, and the page.
    fn write(self) -> Option<String> {
        if self.straight.is_none() && self.gay.is_none() {
            return None;
        }
        let place = |place: Option<Place>| {
            place.map_or("x".into(), |place| {
                let seed = place.seed.map_or("-".into(), |seed| seed.to_string());
                format!("{seed}.{}", place.offset)
            })
        };
        Some(format!("{}_{}_{}", place(self.straight), place(self.gay), self.page))
    }

    fn read(cursor: &str) -> Option<Self> {
        let place = |text: &str| {
            if text == "x" {
                return Some(None);
            }
            let (seed, offset) = text.split_once('.')?;
            let seed = if seed == "-" { None } else { Some(seed.parse().ok()?) };
            Some(Some(Place { seed, offset: offset.parse().ok()? }))
        };
        let (places, page) = cursor.rsplit_once('_')?;
        let (straight, gay) = places.split_once('_')?;
        Some(Self { straight: place(straight)?, gay: place(gay)?, page: page.parse().ok()? })
    }
}

/// The number that a script on the page sets this to.
fn script_number(page: &str, name: &str) -> Option<u64> {
    let (_, rest) = page.split_once(&format!("{name} ="))?;
    rest.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The videos on the page itself.
fn on_page(page: &str) -> Result<Vec<Short>> {
    let (_, script) = page.split_once("JSON_SHORTIES").or_changed("no list of Shorties")?;
    let start = script.find('[').or_changed("an empty list of Shorties")?;
    let mut values = serde_json::Deserializer::from_str(&script[start..]).into_iter();
    read(&values.next().or_changed("no Shorties")??)
}

fn read(videos: &Value) -> Result<Vec<Short>> {
    let videos = videos.as_array().or_changed("no list of Shorties")?;
    let shorts: Vec<_> = videos.iter().filter_map(short).collect();
    if shorts.is_empty() && !videos.is_empty() {
        log::debug!("can't read any of these Shorties: {}", json_shape(&videos[0]));
        return Err(Error::SiteChanged("no Shortie can be read".into()));
    }
    Ok(shorts)
}

fn short(entry: &Value) -> Option<Short> {
    let text = |value: &Value| {
        value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let id = entry["vkey"].as_str().filter(|id| is_id(id))?;
    let streams = video::streams(&entry["mediaDefinitions"]);
    let creator = entry["profileUrl"].as_str().and_then(list::creator_id);
    let creator = creator.zip(text(&entry["name"]));
    let seconds = entry["trackingTimeWatched"]["video_duration"].as_u64();
    let item = VideoItem {
        thumbnail: text(&entry["imageUrl"]),
        duration: seconds.and_then(|seconds| seconds.try_into().ok()).filter(|s| *s > 0),
        height: video::height(&streams),
        creator: creator.map(|(id, name)| CreatorItem {
            id,
            name,
            avatar: text(&entry["avatar"]),
            ai: false,
        }),
        ..VideoItem::new(id, text(&entry["videoTitle"])?)
    };
    let media = (!streams.is_empty()).then_some(Media { streams, subtitles: vec![] });
    Some(Short {
        url: video::url(id),
        media,
        niches: vec![],
        liked: Some(entry["userVoteDetail"] == 1),
        view_ticket: send::view_ticket(entry),
        item,
    })
}

/// The next few of a section, and where it goes on.
async fn more(section: &str, place: Place, token: &str) -> Result<(Vec<Short>, Option<Place>)> {
    let seed = place.seed.map_or(String::new(), |seed| format!("&seed={seed}"));
    let url = format!(
        "{SITE}/shorties/get?orientation={section}&token={}&offset={}{seed}",
        encode(token),
        place.offset
    );
    // As the site's own script does.
    let request = Request::get(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("X-Request-Token", token)
        .header("Referer", &format!("{SITE}/shorties"));
    let answer = request.send().await?;
    let answer: Value = serde_json::from_slice(&answer.body)?;
    let shorts = read(&answer["videos"])?;
    let next = if shorts.is_empty() { None } else { place.next(&answer) };
    Ok((shorts, next))
}

/// Each page starts with the site's own page, because the site refuses to say more without its cookies
/// and its token, and both only last for this call.
pub async fn shorts(cursor: Option<String>, longest: Longest) -> Result<ShortPage> {
    let places = match &cursor {
        Some(cursor) => Some(Places::read(cursor).ok_or(Error::NotFound)?),
        None => None,
    };
    let page = page(&format!("{SITE}/shorties")).await?;
    let first = on_page(&page)?;
    let token = {
        let html = Html::parse_document(&page);
        let element = list::first(html.root_element(), "#shorties[data-token]");
        let token = element.and_then(|element| element.attr("data-token")).unwrap_or_default();
        token.to_owned()
    };
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::SiteChanged("no token for more Shorties".into()));
    }
    let places = places.unwrap_or_else(|| {
        let number = |name| script_number(&page, name);
        let straight = Place { seed: number("ddSeed"), offset: number("ddOffset").unwrap_or(0) };
        Places { straight: Some(straight), gay: Some(Place::default()), page: 0 }
    });

    let mut sections = vec![first];
    let mut next = Places { page: places.page.saturating_add(1), ..Places::default() };
    for (section, place, next) in
        [("gay", places.gay, &mut next.gay), ("straight", places.straight, &mut next.straight)]
    {
        let Some(place) = place else { continue };
        match more(section, place, &token).await {
            Ok((shorts, more)) => {
                sections.push(shorts);
                *next = more;
            }
            // It may need a pause, so this doesn't ask for more.
            Err(error @ Error::Request(RequestError::Status(403 | 429))) => return Err(error),
            Err(error) => {
                log::warn!("a section of the Shorties is missing: {error:?}");
                *next = Some(place);
            }
        }
    }
    let mut items = match <[_; 3]>::try_from(sections) {
        // Half of each section.
        Ok([first, gay, straight]) => {
            interleave([gay, first.into_iter().chain(straight).collect()])
        }
        Err(sections) => interleave(sections),
    };
    let mut seen = HashSet::new();
    items.retain(|short| longest.allows(short) && seen.insert(short.item.id.clone()));
    // Without an account, the site says the same as about a video that isn't liked.
    if !logged_in() {
        items.iter_mut().for_each(|short| short.liked = None);
    }
    Ok(ShortPage { items, next: next.write() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../tests/shorties.html");

    #[test]
    fn reads_the_page() {
        let shorts = on_page(PAGE).unwrap();
        assert_eq!(shorts.len(), 2);
        let Short { item, url, media, .. } = &shorts[0];
        assert_eq!((item.id.as_str(), item.title.as_str()), ("6a00000000001", "Sample & Title 1"));
        assert_eq!((item.duration, item.height), (Some(61), Some(1080)));
        assert_eq!(item.creator.as_ref().unwrap().id, "model/sample-model-1");
        assert_eq!(url, "https://www.pornhub.com/view_video.php?viewkey=6a00000000001");
        assert_eq!(shorts[0].liked, Some(false));
        // The list of MP4 files isn't a stream.
        assert_eq!(media.as_ref().unwrap().streams.len(), 2);
        assert_eq!(script_number(PAGE, "ddSeed"), Some(1_234_567_890));
        assert_eq!(script_number(PAGE, "ddOffset"), Some(10));
    }

    #[test]
    fn leaves_out_long_ones() {
        let mut short = on_page(PAGE).unwrap().remove(0);
        assert_eq!(short.item.duration, Some(61));
        assert!(Longest::default().allows(&short) && Longest::Minutes2.allows(&short));
        assert!(!Longest::Minutes1.allows(&short));
        short.item.duration = None;
        assert!(Longest::Minutes1.allows(&short), "nobody knows");
    }

    #[test]
    fn notices_a_changed_page() {
        assert!(matches!(on_page("<html>"), Err(Error::SiteChanged(_))));
        assert!(matches!(on_page("JSON_SHORTIES = [{}]"), Err(Error::SiteChanged(_))));
        assert_eq!(on_page("JSON_SHORTIES = []").map(|shorts| shorts.len()), Ok(0));
    }

    #[test]
    fn goes_on_at_the_same_offset() {
        let place = Place { seed: Some(7), offset: 10 };
        let next = |answer: &str| place.next(&serde_json::from_str(answer).unwrap());
        assert_eq!(next(r#"{"isEmpty": false, "offset": 10, "seed": 7}"#), Some(place));
        assert_eq!(next(r#"{"offset": 20}"#), Some(Place { offset: 20, ..place }));
        assert_eq!(next(r#"{"isEmpty": true, "offset": 20}"#), None);
        assert_eq!(next(r#"{"offset": 0}"#), None);
        assert_eq!(next("{}"), None);
    }

    #[test]
    fn remembers_where_both_sections_go_on() {
        let straight = Some(Place { seed: Some(12), offset: 5 });
        let places = Places { straight, gay: None, page: 3 };
        assert_eq!(places.write().as_deref(), Some("12.5_x_3"));
        assert_eq!(Places::read("12.5_x_3"), Some(places));
        assert_eq!(Places::read("-.0_1.2_1").unwrap().straight, Some(Place::default()));
        assert_eq!(Places::default().write(), None);
        assert_eq!(Places::read("1&a=b"), None);
    }
}
