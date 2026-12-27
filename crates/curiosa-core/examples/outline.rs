//! Shows how the pages are built that a site only shows to someone who is logged in, for writing
//! plugins.
//!
//! ```sh
//! cargo run -p curiosa-core --example outline -- HOST STEP...
//! ```
//!
//! It uses the login of the first browser that has cookies for the site, and takes these steps in
//! turn. Give each one as a single argument, or on a line of its own to the standard input. The latter
//! keeps the page while you decide what else to look at, without loading it again.
//!
//! - `cookies` shows the names of the cookies.
//! - `anonymous` leaves the login out from here on.
//! - `cookie NAME=VALUE` replaces a cookie, and `cookie NAME` removes it.
//! - `wait SECONDS` changes the pause before each page, which is 5 seconds at first.
//! - `/path` loads a page. `{me}` in it is the user name, from the first link to `/users/` on the
//!   page before. Anything but a normal answer ends the run, because the site may have had enough.
//! - `@key.key` loads the page whose address is there in the JSON of the page before.
//! - `json` shows the keys of the page's JSON, and `json key.key` one part of it.
//! - `css SELECTOR` shows the first three elements that match, and how many there are.
//! - `ids` lists the IDs in the page, for finding lists.
//! - `has TEXT` says whether the page contains this text.
//! - `known key.key NAME` says how many items of a list in the JSON were in the same list the last times
//!   that this step ran, by their value `NAME`, such as `id`. It shows whether a list is personal.
//! - `scripts` lists the script files of the page, and `script NAME TEXT` shows where the one with this
//!   name uses this text. Everyone gets the same scripts, so they aren't masked.
//! - `ajax` asks for pages like a script does from here on.
//! - `is key.key TEXT` says whether this is the text in the JSON.
//!
//! Only tags, classes and keys are printed. Texts, numbers, names and the values of cookies are not,
//! but some classes on a site's pages say what country or section someone uses. So look through the
//! output before sharing it.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use curiosa_core::types::{Header, Method};
use curiosa_core::{Browser, Cookie, Cookies, Fetch, Request, installed_browsers, masked_url};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

const MAX_LINES: usize = 400;

/// Digits can be the number of an account.
fn mask(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect()
}

fn tag(element: ElementRef) -> String {
    let mut line = element.value().name().to_owned();
    for (name, value) in element.value().attrs() {
        line += &match name {
            "class" => value.split_whitespace().map(|class| format!(".{}", mask(class))).collect(),
            "id" => format!("#{}", mask(value)),
            "href" | "src" | "action" => format!(" {name}={}", masked_url(value)),
            name => format!(" {}", mask(name)),
        };
    }
    let mut texts = element.children().filter_map(|node| node.value().as_text());
    if texts.any(|text| !text.trim().is_empty()) { line + " (text)" } else { line }
}

/// Of several elements in a row that look the same, only the first. How many there are can say something
/// about the account.
fn outline(element: ElementRef, depth: usize, lines: &mut Vec<String>) {
    lines.push(format!("{}{}", "  ".repeat(depth), tag(element)));
    let mut last: Option<(String, usize)> = None;
    let finish = |last: &mut Option<(String, usize)>, lines: &mut Vec<String>| {
        if let Some((_, 1..)) = last.take() {
            lines.push(format!("{}... more like this", "  ".repeat(depth + 1)));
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
            lines.push(format!("{indent}{name}: {}", masked_url(text)));
        }
        Value::String(text) => {
            let kind = if text.is_empty() { "empty text" } else { "text" };
            lines.push(format!("{indent}{name}: {kind}"));
        }
        Value::Array(items) => {
            let kind = if items.is_empty() { "no items" } else { "items" };
            lines.push(format!("{indent}{name}: {kind}"));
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

/// What a page says that is there instead of the real one.
const REFUSALS: &[&str] =
    &["RNKEY", "go()", "captcha", "cf-chl", "Just a moment", "Access Denied", "sfw-page", "login"];

struct Site {
    http: Browser,
    address: String,
    login: Vec<Cookie>,
    cookies: Cookies,
    pause: Duration,
    /// Whether to ask like a script does.
    ajax: bool,
    /// Lists from the step `known`.
    known: Vec<HashSet<String>>,
}

impl Site {
    async fn get(&self, path: &str) -> Result<String> {
        let mut path = path.to_owned();
        for _ in 0..5 {
            tokio::time::sleep(self.pause).await;
            let accept = Header { name: "accept-language".into(), value: "en-US,en;q=0.9".into() };
            let mut headers = vec![accept];
            if self.ajax {
                let value = "XMLHttpRequest".into();
                headers.push(Header { name: "x-requested-with".into(), value });
            }
            let request = Request {
                method: Method::Get,
                url: format!("{}{path}", self.address).parse()?,
                headers,
                body: vec![],
                cookies: self.cookies.clone(),
            };
            let response = self.http.fetch(request).await.map_err(|error| format!("{error:?}"))?;
            let status = response.status;
            println!("\n== {}: {status}", masked_url(&path));
            let location =
                response.headers.iter().find(|h| h.name.eq_ignore_ascii_case("location"));
            if let Some(to) = location {
                println!("goes to {}", masked_url(&to.value));
                // Never sends the login anywhere else.
                let to = to.value.strip_prefix(&self.address).unwrap_or(&to.value);
                if !to.starts_with('/') || to.starts_with("//") {
                    return Err("another host".into());
                }
                path = to.into();
                continue;
            }
            let body = response.body.read(16 << 20).await.map_err(|error| format!("{error:?}"))?;
            let body = String::from_utf8_lossy(&body).into_owned();
            if status != 200 {
                let signs: Vec<_> = REFUSALS.iter().filter(|sign| body.contains(**sign)).collect();
                return Err(format!("stopped at {status}, a page with {signs:?}").into());
            }
            return Ok(body);
        }
        Err("too many redirects".into())
    }
}

/// The JSON of a page, or the page itself if it is JSON.
fn json_of(page: &str) -> Result<Value> {
    let json = page.split_once("window.initials").and_then(|(_, rest)| rest.split_once('='));
    let json = json.map_or(page, |(_, json)| json);
    Ok(serde_json::Deserializer::from_str(json).into_iter().next().ok_or("no JSON")??)
}

fn part<'a>(value: &'a Value, keys: &str) -> Option<&'a Value> {
    keys.split('.').try_fold(value, |value, key| match key.parse::<usize>() {
        Ok(index) if value.is_array() => value.get(index),
        _ => value.get(key),
    })
}

fn show_json(page: &str, keys: &str) -> Result<Vec<String>> {
    let value = json_of(page)?;
    let mut lines = Vec::new();
    if keys.is_empty() {
        // Only what there is, because all of it is long.
        let kind = |value: &Value| match value {
            Value::Object(_) => "keys",
            Value::Array(_) => "items",
            Value::Null => "null",
            _ => "value",
        };
        let map: BTreeMap<_, _> = value.as_object().ok_or("not an object")?.iter().collect();
        lines.extend(map.into_iter().map(|(key, value)| format!("{}: {}", mask(key), kind(value))));
    } else {
        match part(&value, keys) {
            Some(value) => outline_json(value, "", 0, &mut lines),
            None => lines.push("no such key".into()),
        }
    }
    Ok(lines)
}

fn show_html(page: &str, selector: &str) -> Result<Vec<String>> {
    let page = Html::parse_document(page);
    let selector = Selector::parse(selector).map_err(|_| "not a CSS selector")?;
    let mut lines = Vec::new();
    let count = page.select(&selector).count();
    let count = if count > 3 { "more than 3".into() } else { count.to_string() };
    lines.push(format!("{count} elements"));
    for element in page.select(&selector).take(3) {
        outline(element, 0, &mut lines);
    }
    Ok(lines)
}

/// The names and addresses of a page's script files.
fn script_files(page: &str) -> Vec<(String, String)> {
    let html = Html::parse_document(page);
    let selector = Selector::parse("script[src]").expect("a selector");
    let files = html.select(&selector).filter_map(|script| {
        let url = script.attr("src")?;
        let name = url.split(['?', '#']).next()?.rsplit('/').next()?;
        Some((name.to_owned(), url.to_owned()))
    });
    files.collect()
}

async fn step(site: &mut Site, page: &mut String, step: &str) -> Result<()> {
    let (command, rest) = step.split_once(' ').unwrap_or((step, ""));
    let mut lines = Vec::new();
    match command {
        "cookies" => {
            for cookie in &site.login {
                let kind = if cookie.host_only { "only this host" } else { "with subdomains" };
                let end = if cookie.expires.is_some() { "" } else { ", until the browser closes" };
                let (name, path) = (mask(&cookie.name), mask(&cookie.path));
                lines.push(format!("{name} ({kind}, {path}{end})"));
            }
        }
        "anonymous" => {
            site.login.clear();
            site.cookies = Cookies::of(&[], site.cookies.engine());
        }
        "cookie" => {
            let (name, value) = rest.split_once('=').unwrap_or((rest, ""));
            let old = site.login.iter().position(|cookie| cookie.name == name);
            let old = old.ok_or("the login has no such cookie")?;
            if value.is_empty() {
                site.login.remove(old);
            } else {
                site.login[old].value = value.into();
            }
            site.cookies = Cookies::of(&site.login, site.cookies.engine());
        }
        "wait" => site.pause = Duration::from_secs(rest.parse()?),
        "json" => lines = show_json(page, rest).unwrap_or_else(|error| vec![error.to_string()]),
        "ids" => {
            let html = Html::parse_document(page);
            let selector = Selector::parse("ul[id], section[id], div[id]").expect("a selector");
            let ids = html.select(&selector).filter_map(|element| element.attr("id"));
            // Those with a number are for a single video or person.
            let ids = ids.filter(|id| !id.contains(|c: char| c.is_ascii_digit()));
            lines.extend(ids.map(Into::into));
        }
        "has" => lines.push(page.contains(rest).to_string()),
        "is" => {
            let (keys, text) = rest.split_once(' ').ok_or("which key and text?")?;
            let json = json_of(page)?;
            lines.push((part(&json, keys).and_then(Value::as_str) == Some(text)).to_string());
        }
        "known" => {
            let (keys, name) = rest.split_once(' ').ok_or("which list and value?")?;
            let json = json_of(page)?;
            let items = part(&json, keys).and_then(Value::as_array).ok_or("no list there")?;
            let items: HashSet<_> = items.iter().map(|item| item[name].to_string()).collect();
            for (index, before) in site.known.iter().enumerate() {
                let same = items.intersection(before).count() * 100 / items.len().max(1);
                lines.push(format!("{same} % were in list {}", index + 1));
            }
            site.known.push(items);
        }
        "ajax" => site.ajax = true,
        "scripts" => lines.extend(script_files(page).into_iter().map(|(name, _)| name)),
        "script" => {
            let (name, text) = rest.split_once(' ').ok_or("which script and text?")?;
            let mut files = script_files(page).into_iter();
            let (_, url) = files.find(|(file, _)| file == name).ok_or("no such script")?;
            let url = url::Url::parse(&site.address)?.join(&url)?;
            let request = Request {
                method: Method::Get,
                url,
                headers: vec![],
                body: vec![],
                // Not the login.
                cookies: Cookies::default(),
            };
            let response = site.http.fetch(request).await.map_err(|error| format!("{error:?}"))?;
            let script = response.body.read(16 << 20).await.map_err(|e| format!("{e:?}"))?;
            let script = String::from_utf8_lossy(&script);
            for (at, _) in script.match_indices(text).take(8) {
                let start = script.floor_char_boundary(at.saturating_sub(400));
                let end = script.ceil_char_boundary((at + 800).min(script.len()));
                lines.push(format!("… {} …", &script[start..end]));
            }
        }
        "css" => lines = show_html(page, rest).unwrap_or_else(|error| vec![error.to_string()]),
        _ => {
            let mut path = match command.strip_prefix('@') {
                Some(keys) => {
                    let json = json_of(page)?;
                    let url =
                        part(&json, keys).and_then(Value::as_str).ok_or("no address there")?;
                    url.strip_prefix(&site.address).unwrap_or(url).to_owned()
                }
                None => step.to_owned(),
            };
            if !path.starts_with('/') || path.starts_with("//") {
                return Err("not a step, or another host".into());
            }
            if path.contains("{me}") {
                let me = page.split("/users/").nth(1);
                let me = me.and_then(|rest| rest.split(['"', '/', '?', '\\']).next());
                path = path.replace("{me}", me.ok_or("no link to a user on the page before")?);
            }
            *page = site.get(&path).await?;
            return Ok(());
        }
    }
    println!("\n-- {step}");
    let all = lines.len();
    lines.truncate(MAX_LINES);
    println!("{}", lines.join("\n"));
    if all > MAX_LINES {
        println!("(only {MAX_LINES} of {all} lines)");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [host, steps @ ..] = &*args else { return Err("which host?".into()) };
    let address = format!("https://{host}");
    let mut found = None;
    for browser in installed_browsers() {
        for (index, profile) in browser.profiles().iter().enumerate() {
            let cookies = browser.cookies(profile, std::slice::from_ref(&address)).await;
            let cookies = cookies.unwrap_or_default();
            if !cookies.is_empty() && found.is_none() {
                println!("the login is from {}, profile {index}", browser.name);
                found = Some((cookies, browser.engine()));
            }
        }
    }
    let (login, engine) = found.ok_or("no browser has cookies for this site")?;
    let cookies = Cookies::of(&login, engine);
    let http = Browser::new()?;
    let mut site = Site {
        http,
        address,
        login,
        cookies,
        pause: Duration::from_secs(5),
        ajax: false,
        known: vec![],
    };
    let mut page = String::new();
    if steps.is_empty() {
        for one in std::io::stdin().lines() {
            step(&mut site, &mut page, one?.trim()).await?;
        }
    }
    for one in steps {
        step(&mut site, &mut page, one).await?;
    }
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
            "  a.b.a href=/users/*/videos?page=2&q (text)",
            "  ... more like this",
            "  a.c (text)",
        ];
        let mut found = lines.clone();
        found[0] = found[0].replace(" title#user-000", "#user-000 title");
        assert_eq!(found, expected);

        lines.clear();
        let json = serde_json::json!({ "a": ["Ann"], "b": 7, "c": "https://x.com/users/ann" });
        outline_json(&json, "", 0, &mut lines);
        let expected =
            [": 3 keys", "  a: items", "    0: text", "  b: number", "  c: x.com/users/*"];
        assert_eq!(lines, expected);
    }
}
