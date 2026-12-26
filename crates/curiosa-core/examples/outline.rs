//! Shows how a page is built that a site only shows to someone who is logged in, for writing plugins.
//!
//! ```sh
//! cargo run -p curiosa-core --example outline -- HOST cookies
//! cargo run -p curiosa-core --example outline -- HOST /path [CSS selector]
//! cargo run -p curiosa-core --example outline -- HOST /path json [key.key]
//! ```
//!
//! It uses the login of the first browser that has cookies for the site. Only tags, classes and keys
//! are printed. Texts, numbers, names and the values of cookies are not, so the output can be shared.
//! In a path, `{me}` stands for the user name, which is taken from the first link to `/users/`.

use std::collections::BTreeMap;

use curiosa_core::types::{Header, Method};
use curiosa_core::{Browser, Cookies, Fetch, Request, installed_browsers};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

const MAX_LINES: usize = 400;

/// The parts of addresses that belong to the site. Anything else could be a name.
const KNOWN: &[&str] = &[
    "account",
    "authenticate",
    "channel",
    "channels",
    "creators",
    "favorite",
    "favorites",
    "feed",
    "feeds",
    "following",
    "gay",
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
    "pornstars",
    "premium",
    "profile",
    "public",
    "recent",
    "recommended",
    "settings",
    "shemale",
    "signout",
    "subscriptions",
    "user",
    "users",
    "video",
    "videos",
    "view_video.php",
    "watched",
    "watch-later",
];

/// Digits can be the number of an account.
fn mask(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect()
}

fn mask_url(url: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let (start, path) = match path.split_once("://") {
        // Other hosts matter for pictures.
        Some((_, rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            (format!("{}/", mask(host)), path)
        }
        None => (String::new(), path),
    };
    let known = |part: &str| {
        if part.is_empty() || KNOWN.contains(&part) { part.into() } else { "*".to_owned() }
    };
    let path: Vec<_> = path.split('/').map(known).collect();
    let keys: Vec<_> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, _)| mask(key))
        .collect();
    let query = if keys.is_empty() { String::new() } else { format!("?{}", keys.join("&")) };
    format!("{start}{}{query}", path.join("/"))
}

fn tag(element: ElementRef) -> String {
    let mut line = element.value().name().to_owned();
    for (name, value) in element.value().attrs() {
        line += &match name {
            "class" => value.split_whitespace().map(|class| format!(".{}", mask(class))).collect(),
            "id" => format!("#{}", mask(value)),
            "href" | "src" | "action" => format!(" {name}={}", mask_url(value)),
            name => format!(" {}", mask(name)),
        };
    }
    let own: usize =
        element.children().filter_map(|n| Some(n.value().as_text()?.trim().len())).sum();
    if own > 0 { line + &format!(" (text, {own})") } else { line }
}

/// Of several elements in a row that look the same, only the first.
fn outline(element: ElementRef, depth: usize, lines: &mut Vec<String>) {
    lines.push(format!("{}{}", "  ".repeat(depth), tag(element)));
    let mut last: Option<(String, usize)> = None;
    let finish = |last: &mut Option<(String, usize)>, lines: &mut Vec<String>| {
        if let Some((_, more @ 1..)) = last.take() {
            lines.push(format!("{}... {more} more like this", "  ".repeat(depth + 1)));
        }
    };
    for child in element.child_elements() {
        if ["script", "style", "svg", "noscript"].contains(&child.value().name()) {
            continue;
        }
        let mut classes: Vec<_> = child.value().classes().map(mask).collect();
        classes.sort();
        let kind = format!("{} {}", child.value().name(), classes.join(" "));
        match &mut last {
            Some((same, more)) if *same == kind => *more += 1,
            _ => {
                finish(&mut last, lines);
                outline(child, depth + 1, lines);
                last = Some((kind, 0));
            }
        }
    }
    finish(&mut last, lines);
}

fn outline_json(value: &Value, name: &str, depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    let name = mask(name);
    match value {
        Value::Null => lines.push(format!("{indent}{name}: null")),
        Value::Bool(value) => lines.push(format!("{indent}{name}: {value}")),
        Value::Number(_) => lines.push(format!("{indent}{name}: number")),
        Value::String(text) if text.starts_with("http") || text.starts_with('/') => {
            lines.push(format!("{indent}{name}: {}", mask_url(text)));
        }
        Value::String(text) => lines.push(format!("{indent}{name}: text, {}", text.len())),
        Value::Array(items) => {
            lines.push(format!("{indent}{name}: {} items", items.len()));
            if let Some(first) = items.first().filter(|_| depth < 6) {
                outline_json(first, "0", depth + 1, lines);
            }
        }
        Value::Object(map) => {
            lines.push(format!("{indent}{name}: {} keys", map.len()));
            for (key, value) in map.iter().filter(|_| depth < 6) {
                outline_json(value, key, depth + 1, lines);
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [host, path, more @ ..] = &*args else { return Err("which host and path?".into()) };
    let address = format!("https://{host}");

    let mut login = None;
    for browser in installed_browsers() {
        for (index, profile) in browser.profiles().iter().enumerate() {
            let cookies = browser.cookies(profile, std::slice::from_ref(&address)).await;
            let result = cookies.as_ref().map(Vec::len);
            println!("{}, profile {index}: {result:?} cookies", browser.name);
            if let Ok(cookies) = cookies
                && !cookies.is_empty()
                && login.is_none()
            {
                login = Some((cookies, browser.engine()));
            }
        }
    }
    let (login, engine) = login.ok_or("no browser has cookies for this site")?;
    if path == "cookies" {
        for cookie in login {
            let kind = if cookie.host_only { "only this host" } else { "with subdomains" };
            let end = if cookie.expires.is_some() { "" } else { ", until the browser closes" };
            println!("{} ({kind}, {}{end})", mask(&cookie.name), mask(&cookie.path));
        }
        return Ok(());
    }

    let http = Browser::new()?;
    let get = async |path: &str| -> Result<String> {
        let mut path = path.to_owned();
        for _ in 0..5 {
            let accept = Header { name: "accept-language".into(), value: "en-US,en;q=0.9".into() };
            let request = Request {
                method: Method::Get,
                url: format!("{address}{path}").parse()?,
                headers: vec![accept],
                body: vec![],
                cookies: Cookies::of(&login, engine),
            };
            let response = http.fetch(request).await.map_err(|error| format!("{error:?}"))?;
            println!("{}: {}", mask_url(&path), response.status);
            let location =
                response.headers.iter().find(|h| h.name.eq_ignore_ascii_case("location"));
            match location {
                Some(to) => {
                    println!("  goes to {}", mask_url(&to.value));
                    // Never sends the login anywhere else.
                    let to = to.value.strip_prefix(&address).unwrap_or(&to.value);
                    if !to.starts_with('/') || to.starts_with("//") {
                        return Err("another host".into());
                    }
                    path = to.into();
                }
                None => {
                    let body = response.body.read(16 << 20).await;
                    let body = body.map_err(|error| format!("{error:?}"))?;
                    return Ok(String::from_utf8_lossy(&body).into_owned());
                }
            }
        }
        Err("too many redirects".into())
    };

    let mut path = path.clone();
    if path.contains("{me}") {
        let front = get("/").await?;
        let me =
            front.split("/users/").nth(1).and_then(|rest| rest.split(['"', '/', '?', '\\']).next());
        path = path.replace("{me}", me.ok_or("no link to a user on the front page")?);
    }
    let page = get(&path).await?;
    let mut lines = Vec::new();
    if more.first().is_some_and(|kind| kind == "json") {
        let json = page.split_once("window.initials").and_then(|(_, rest)| rest.split_once('='));
        let json = json.map_or(&*page, |(_, json)| json);
        let mut values = serde_json::Deserializer::from_str(json).into_iter::<Value>();
        let mut value = values.next().ok_or("no JSON")??;
        for key in more.get(1).iter().flat_map(|keys| keys.split('.')) {
            value = value.get(key).cloned().ok_or("no such key")?;
        }
        if more.len() == 1 {
            // Only what there is, because all of it is long.
            let kind = |value: &Value| match value {
                Value::Object(map) => format!("{} keys", map.len()),
                Value::Array(items) => format!("{} items", items.len()),
                Value::Null => "null".into(),
                _ => "value".into(),
            };
            let keys: BTreeMap<_, _> = value.as_object().ok_or("not an object")?.iter().collect();
            lines.extend(
                keys.into_iter().map(|(key, value)| format!("{}: {}", mask(key), kind(value))),
            );
        } else {
            outline_json(&value, "", 0, &mut lines);
        }
    } else {
        let page = Html::parse_document(&page);
        let selector = more.first().map_or("body", String::as_str);
        let selector = Selector::parse(selector).map_err(|_| "not a CSS selector")?;
        for element in page.select(&selector).take(3) {
            outline(element, 0, &mut lines);
        }
    }
    let all = lines.len();
    lines.truncate(MAX_LINES);
    println!("{}\n{all} lines, {} shown", lines.join("\n"), lines.len());
    Ok(())
}

/// Run them with `cargo test -p curiosa-core --example outline`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_no_names_or_texts() {
        let page = Html::parse_document(
            r#"<div id="user-123" title="Ann"><a class="b a" href="/users/ann/videos?page=2&q=ann">Ann</a>
            <a class="a b" href="/model/bea">Bea</a><a class="c">Cay</a><script>ann</script></div>"#,
        );
        let mut lines = Vec::new();
        let div = page.select(&Selector::parse("div").unwrap()).next().unwrap();
        outline(div, 0, &mut lines);
        let expected = [
            "div#user-000 title",
            "  a.b.a href=/users/*/videos?page&q (text, 3)",
            "  ... 1 more like this",
            "  a.c (text, 3)",
        ];
        let mut found = lines.clone();
        found[0] = found[0].replace(" title#user-000", "#user-000 title");
        assert_eq!(found, expected);

        lines.clear();
        let json = serde_json::json!({ "a": ["Ann"], "b": 7, "c": "https://x.com/users/ann" });
        outline_json(&json, "", 0, &mut lines);
        let expected =
            [": 3 keys", "  a: 1 items", "    0: text, 3", "  b: number", "  c: x.com/users/*"];
        assert_eq!(lines, expected);
    }
}
