//! The IDs of videos and creators, and the server's addresses for them.

use curiosa_plugin::{Error, Link, Result, encode};
use percent_encoding::percent_decode_str;

/// Encodes one part of a path.
fn segment(text: &str) -> String {
    // A real plus is `%2B` by now.
    encode(text).replace('+', "%20")
}

fn decode(text: &str) -> Option<String> {
    Some(percent_decode_str(text).decode_utf8().ok()?.into_owned())
}

/// Where the API has a video. The server gives it an ID that stays when the file moves, but only once it
/// has read a new file. Until then, and in pasted addresses, the path takes its place. They can't be
/// mixed up, because paths have an ending such as `.mp4`.
pub fn item(id: &str) -> Result<String> {
    if is_servers(id) { Ok(format!("by-id/{id}")) } else { Ok(format!("items/{}", file(id)?)) }
}

/// Whether it is an ID from the server. What it is made of is not our business.
pub fn is_servers(id: &str) -> bool {
    let fine = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
    !id.is_empty() && id.len() <= 128 && id.bytes().all(fine)
}

/// The path of a file in the library, ready for an address.
///
/// Fails for what can't be a file there, so that an ID never means something else in an address.
pub fn file(id: &str) -> Result<String> {
    // The server refuses hidden files too.
    let fine =
        |part: &str| !part.is_empty() && !part.starts_with('.') && !part.contains(['\\', '\0']);
    let (_, extension) = id.rsplit_once('.').ok_or(Error::NotFound)?;
    let media = extension.len() <= 5 && extension.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if extension.is_empty() || !media || !id.split('/').all(fine) {
        return Err(Error::NotFound);
    }
    Ok(id.split('/').map(segment).collect::<Vec<_>>().join("/"))
}

/// Lewdex has no pages for creators, only searches for a name in one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Performer,
    Studio,
}

impl Kind {
    /// As in the server's search.
    fn name(self) -> &'static str {
        match self {
            Self::Performer => "performer",
            Self::Studio => "studio",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Performer, Self::Studio].into_iter().find(|kind| kind.name() == name)
    }
}

/// Someone whose videos can be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creator {
    pub kind: Kind,
    pub name: String,
}

impl Creator {
    /// Such as `performer/Jane%20Doe`.
    pub fn id(&self) -> String {
        format!("{}/{}", self.kind.name(), segment(&self.name))
    }

    pub fn from_id(id: &str) -> Result<Self> {
        let (kind, name) = id.split_once('/').ok_or(Error::NotFound)?;
        let kind = Kind::named(kind).ok_or(Error::NotFound)?;
        let name = decode(name).filter(|name| !["", " ", ".", ".."].contains(&name.as_str()));
        let creator = Self { kind, name: name.ok_or(Error::NotFound)? };
        // Only one way to write each, or subscriptions could have someone twice.
        if creator.id() == id { Ok(creator) } else { Err(Error::NotFound) }
    }

    /// The filter for the server's search.
    pub fn filter(&self) -> String {
        format!("{}={}", self.kind.name(), encode(&self.name))
    }
}

/// Recognises a page of the server.
pub fn parse(server: &str, url: &str) -> Option<Link> {
    let path = url.strip_prefix(server)?.strip_prefix('/')?;
    let path = path.split('#').next()?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    if let Some(path) = path.strip_prefix("view/") {
        let id = decode(path)?;
        return file(&id).is_ok().then_some(Link::Video(id));
    }
    if path != "search" {
        return None;
    }
    // The page also has the fields that nobody filled in.
    let fields = query.split('&').filter_map(|field| field.split_once('='));
    let mut found = None;
    let text = |value: &str| decode(&value.replace('+', " "));
    for (key, value) in fields {
        match (Kind::named(key), value) {
            (_, "") => {}
            (Some(kind), value) if found.is_none() => {
                found = Some(Creator { kind, name: text(value)? });
            }
            (None, _) if ["sort", "dir", "kind"].contains(&key) => {}
            // A search for something else, too.
            _ => return None,
        }
    }
    let id = found?.id();
    Creator::from_id(&id).is_ok().then_some(Link::Creator(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "https://videos.example.com:8443";

    fn video(url: &str) -> Option<String> {
        match parse(SERVER, url)? {
            Link::Video(id) => Some(id),
            Link::Creator(_) => None,
        }
    }

    fn creator(url: &str) -> Option<String> {
        match parse(SERVER, url)? {
            Link::Creator(id) => Some(id),
            Link::Video(_) => None,
        }
    }

    #[test]
    fn files_with_strange_names() {
        let id = "films/Some Studio/what? 100% & #1+2.mp4";
        let path = "films/Some%20Studio/what%3F%20100%25%20%26%20%231%2B2.mp4";
        assert_eq!(file(id).unwrap(), path);
        assert_eq!(video(&format!("{SERVER}/view/{path}")).as_deref(), Some(id));
    }

    #[test]
    fn refuses_what_is_no_file() {
        for id in
            ["", "/", "a.", ".mp4", "a/.b/c.mp4", "a/../c.mp4", "a//c.mp4", "a\\c.mp4", "a.b?c"]
        {
            assert!(file(id).is_err(), "{id}");
        }
    }

    #[test]
    fn finds_videos_by_id_or_path() {
        let id = "0f3c0f3c0f3c0f3c0f3c0f3c0f3c0f3c";
        assert_eq!(item(id).unwrap(), format!("by-id/{id}"));
        assert_eq!(item("films/a.mp4").unwrap(), "items/films/a.mp4");
        assert!(item("").is_err() && item("a/b").is_err());
    }

    #[test]
    fn creators_have_one_id() {
        for name in ["Jane Doe", "A/B & C", "Zoë 🦀", "100%", "a+b"] {
            let creator = Creator { kind: Kind::Studio, name: name.into() };
            assert_eq!(Creator::from_id(&creator.id()).unwrap(), creator);
        }
        for id in ["studio/Jane Doe", "studio/a%2fb", "tag/a", "studio/", "studio", "studio/%FF"] {
            assert!(Creator::from_id(id).is_err(), "{id}");
        }
    }

    #[test]
    fn recognises_creators() {
        let url = |rest: &str| format!("{SERVER}/search?{rest}");
        let jane = Some("performer/Jane%20Doe".to_owned());
        assert_eq!(creator(&url("performer=Jane+Doe")), jane);
        assert_eq!(creator(&url("q=&performer=Jane%20Doe&sort=added&from=")), jane);
        assert_eq!(creator(&url("q=a&performer=Jane+Doe")), None);
        assert_eq!(creator(&url("performer=Jane+Doe&studio=b")), None);
        assert_eq!(creator(&url("q=a")), None);
    }

    #[test]
    fn refuses_other_servers() {
        assert_eq!(video("https://videos.example.com/view/a/b.mp4"), None);
        assert_eq!(video("https://videos.example.com:84430/view/a/b.mp4"), None);
        assert_eq!(video("https://videos.example.com:8443.evil.test/view/a/b.mp4"), None);
    }
}
