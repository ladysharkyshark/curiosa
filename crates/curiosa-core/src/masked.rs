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
    let known = |part: &str| {
        // `{page}` or the like is a gap that a script fills in.
        let gap = part.starts_with('{') && part.len() < 10;
        let fine = part.is_empty() || gap || is_page(part) || KNOWN.contains(&part);
        if fine { part.into() } else { "*".to_owned() }
    };
    let path: Vec<_> = path.split('/').map(known).collect();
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
