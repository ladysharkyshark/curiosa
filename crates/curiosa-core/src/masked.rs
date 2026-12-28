//! What logs and examples show of addresses.

/// The parts of addresses that belong to the site. Anything else could be a name, or say what someone
/// likes, such as the section of the site that they use.
const KNOWN: &[&str] = &[
    "account",
    "api",
    "authenticate",
    "channel",
    "channel_subscriptions",
    "channels",
    "comment",
    "comment-threads",
    "creators",
    "favorite",
    "favorites",
    "feed",
    "feeds",
    "following",
    "front",
    "get_media",
    "history",
    "liked",
    "likes",
    "login",
    "logout",
    "model",
    "models",
    "my",
    "newest",
    "photos",
    "playlist",
    "playlists",
    "pornstar",
    "pornstar_subscriptions",
    "pornstars",
    "premium",
    "profile",
    "profiles",
    "public",
    "recent",
    "recommended",
    "replies",
    "roots",
    "search",
    "settings",
    "show",
    "signout",
    "subscriptions",
    "upload",
    "user",
    "users",
    "video",
    "videos",
    "view_video.php",
    "watch-later",
    "watched",
];

/// Digits can be the number of an account.
pub(crate) fn mask(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect()
}

/// An address without what could be a name, what someone searched for or a secret: those parts are a
/// `*`, and only the names of the parameters are left. The number of a page stays.
///
/// ```
/// let address = "https://www.example.com/users/ann/videos?page=2&token=abc";
/// assert_eq!(curiosa_core::masked_url(address), "www.example.com/users/*/videos?page=2&token");
/// ```
pub fn masked_url(url: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let (start, path) = match path.split_once("://") {
        // Other hosts matter for pictures.
        Some((_, rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            (format!("{}/", mask(host)), path)
        }
        None => (String::new(), path),
    };
    let is_page = |text: &str| {
        (1..=3).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<_> = path.split('/').collect();
    // A long number can be split into short ones, such as the ID of a video.
    let is_split = |at: usize| {
        [at.checked_sub(1), Some(at + 1)]
            .into_iter()
            .flatten()
            .any(|other| parts.get(other).is_some_and(|part| is_page(part)))
    };
    let known = |(at, part): (usize, &&str)| {
        // `{page}` or the like is a gap that a script fills in.
        let gap = part.starts_with('{') && part.len() < 10;
        let page = is_page(part) && !is_split(at);
        let fine = part.is_empty() || gap || page || KNOWN.contains(part);
        if fine { (*part).into() } else { "*".to_owned() }
    };
    let path: Vec<_> = parts.iter().enumerate().map(known).collect();
    let keys = query.split('&').filter_map(|pair| pair.split_once('='));
    let keys: Vec<_> = keys
        .map(
            |(key, value)| {
                if key == "page" && is_page(value) { format!("page={value}") } else { mask(key) }
            },
        )
        .collect();
    let query = if keys.is_empty() { String::new() } else { format!("?{}", keys.join("&")) };
    format!("{start}{}{query}", path.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_number_is_not_a_page() {
        assert_eq!(masked_url("https://example.com/012/345/678/720p.mp4"), "example.com/*/*/*/*");
        assert_eq!(masked_url("https://example.com/search/12"), "example.com/search/12");
        assert_eq!(masked_url("https://example.com/videos/3/"), "example.com/videos/3/");
    }
}
