//! What the log says about a plugin's calls and requests. It has no names, titles, whole addresses or
//! secrets, because people share it.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use url::Url;

use crate::http::Response;
use crate::masked::masked_url;
use crate::plugin::CallError;
use crate::plugin::bindings::curiosa::plugin::host::Level;
use crate::plugin::bindings::curiosa::plugin::http::Response as Answer;
use crate::types::{
    Account, CommentPage, Creator, CreatorPage, Error, Method, Niche, NichePage, RequestError,
    ShortPage, Video, VideoPage,
};

/// For each call. So a plugin can't fill the disk.
const MAX_MESSAGES: u32 = 1000;
/// In characters.
const MAX_MESSAGE: usize = 4000;
/// The longest page that is taken apart after a refusal, in bytes.
const MAX_REFUSAL: usize = 200_000;
/// How much of its text is kept.
const MAX_WORDS: usize = 80;

/// What log messages about a plugin have as their target, for filters.
pub fn target(id: &str) -> Arc<str> {
    let fine = |c: char| if c.is_ascii_alphanumeric() || "-_".contains(c) { c } else { '_' };
    format!("curiosa_plugin::{}", id.chars().map(fine).collect::<String>()).into()
}

/// One call of a plugin.
#[derive(Clone)]
pub struct Call {
    target: Arc<str>,
    /// Tells calls at the same time from each other.
    number: u64,
    messages: u32,
}

impl Call {
    pub fn new(target: Arc<str>) -> Self {
        static CALLS: AtomicU64 = AtomicU64::new(1);
        Self { target, number: CALLS.fetch_add(1, Ordering::Relaxed), messages: 0 }
    }

    /// Notes the start of the whole call.
    pub fn start(&self, function: &str, login: bool) -> Timed {
        let login = if login { " with a login" } else { "" };
        log::debug!(target: &*self.target, "#{} {function}{login}", self.number);
        self.timed(format!("#{} {function}", self.number))
    }

    /// Notes the start of the request with this number.
    pub fn request(&self, number: u32, method: Method, url: &str, anonymous: bool) -> Timed {
        let method = match method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        };
        let login = if anonymous { " without login" } else { "" };
        let url = masked_url(url);
        self.timed(format!("#{}.{number} {method} {url}{login}", self.number))
    }

    fn timed(&self, what: String) -> Timed {
        Timed { target: self.target.clone(), what, start: Instant::now(), done: false }
    }

    /// More about the answer to the request with this number.
    pub fn about(&self, number: u32, what: &str) {
        log::debug!(target: &*self.target, "#{}.{number} {what}", self.number);
    }

    /// The least important level that is of use.
    pub fn level(&self) -> Option<Level> {
        let is_kept = |level| log::log_enabled!(target: &*self.target, level);
        [
            (log::Level::Trace, Level::Trace),
            (log::Level::Debug, Level::Debug),
            (log::Level::Info, Level::Info),
            (log::Level::Warn, Level::Warn),
            (log::Level::Error, Level::Error),
        ]
        .into_iter()
        .find_map(|(level, theirs)| is_kept(level).then_some(theirs))
    }

    /// A message from the plugin itself. `secrets` are what it knows of the login.
    pub fn message<'a>(
        &mut self,
        level: Level,
        message: &str,
        secrets: impl Iterator<Item = &'a str>,
    ) {
        let level = match level {
            Level::Trace => log::Level::Trace,
            Level::Debug => log::Level::Debug,
            Level::Info => log::Level::Info,
            Level::Warn => log::Level::Warn,
            Level::Error => log::Level::Error,
        };
        if !log::log_enabled!(target: &*self.target, level) || self.messages > MAX_MESSAGES {
            return;
        }
        self.messages += 1;
        let message = if self.messages > MAX_MESSAGES {
            "too many messages, so the rest of this call is left out".into()
        } else {
            clean(message, secrets)
        };
        log::log!(target: &*self.target, level, "#{} {message}", self.number);
    }
}

/// Leaves out secrets, and what could look like another message or control a terminal.
fn clean<'a>(message: &str, secrets: impl Iterator<Item = &'a str>) -> String {
    let mut message = message.to_owned();
    // Shorter ones are in ordinary text too.
    for secret in secrets.filter(|secret| secret.len() > 3) {
        message = message.replace(secret, "(secret)");
    }
    let mut clean = String::new();
    for (index, c) in message.trim_end().chars().enumerate() {
        match c {
            _ if index == MAX_MESSAGE => {
                clean.push('…');
                break;
            }
            '\n' => clean += "\n    ",
            c if c.is_control() => clean.extend(c.escape_default()),
            c => clean.push(c),
        }
    }
    clean
}

/// Something that takes a while. If it's dropped before it has a result, the log says so.
pub struct Timed {
    target: Arc<str>,
    what: String,
    start: Instant,
    done: bool,
}

impl Timed {
    /// Notes how it ended.
    pub fn end(mut self, result: impl fmt::Display) {
        self.done = true;
        let (what, time) = (&self.what, seconds(self.start.elapsed()));
        log::debug!(target: &*self.target, "{what}: {result}, {time}");
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        if !self.done {
            let (what, time) = (&self.what, seconds(self.start.elapsed()));
            log::debug!(target: &*self.target, "{what}: stopped before there was an answer, {time}");
        }
    }
}

fn seconds(time: Duration) -> String {
    format!("{:.2} s", time.as_secs_f32())
}

/// The answer to a request: its status, and for errors also what helps to find out who refused it.
/// `moved_to` is the last address, if there were redirects.
pub fn answer(response: &Response, moved_to: Option<&str>) -> String {
    let mut text = response.status.to_string();
    if let Some(url) = moved_to {
        text += &format!(" from {}", masked_url(url));
    }
    let failed = !(200..300).contains(&response.status);
    for name in ["server", "retry-after", "cf-mitigated"].iter().filter(|_| failed) {
        if let Some(value) = response.header(name) {
            text += &format!(", {name}: {}", clean(value, std::iter::empty()));
        }
    }
    text
}

/// Words that tell what kind of page it is. Only these get into the log, not what else is on it.
const SIGNS: [&str; 20] = [
    "captcha",
    "turnstile",
    "cf-chl",
    "just a moment",
    "challenge",
    "access denied",
    "forbidden",
    "blocked",
    "unusual",
    "automated",
    "robot",
    "too many requests",
    "vpn",
    "proxy",
    "your region",
    "your country",
    "verify your age",
    "age verification",
    "enable javascript",
    "page not found",
];

/// What a refused request got instead of its page, to find out why from a log that someone shares.
/// Its words are left out if they could have something from the account.
pub fn refusal(url: &str, response: &Answer, has_login: bool) -> Option<String> {
    if !matches!(response.status, 401 | 403 | 429 | 451 | 503) {
        return None;
    }
    let page = String::from_utf8_lossy(&response.body);
    let lower = page.to_lowercase();
    let signs = SIGNS.iter().filter(|sign| lower.contains(&sign.to_lowercase()));
    let signs: Vec<_> = signs.copied().collect();
    // Without the values, because they can identify the visitor.
    let headers: Vec<_> = response.headers.iter().map(|header| header.name.as_str()).collect();
    let mut text = format!("refused; signs: {}; headers: {}", signs.join(", "), headers.join(" "));
    // The site's usual pages are longer. They would only fill the log.
    if page.len() < MAX_REFUSAL {
        let parts = parts(&page);
        let count = |tag| parts.iter().filter(|part| part.tag == tag).count();
        let text_of = |tag| parts.iter().filter(move |part| part.tag == tag).map(|part| part.text);
        let scripts = parts.iter().filter(|part| part.tag == "script").map(|script| {
            let from = script.attributes.split_once("src=").map(|(_, from)| from);
            let from =
                from.and_then(|from| from.split(['"', '\'', ' ']).find(|part| !part.is_empty()));
            from.map_or_else(|| format!("{} letters", script.text.len()), masked_url)
        });
        text += &format!("; scripts: {}", scripts.collect::<Vec<_>>().join(", "));
        text += &format!("; forms: {}, frames: {}", count("form"), count("iframe"));
        if !has_login {
            text += &format!("; title: {}", harmless(text_of("title"), url));
            let unseen = ["script", "style", "title", "noscript"];
            let words = parts.iter().filter(|part| !unseen.contains(&&*part.tag));
            text += &format!("; words: {}", harmless(words.map(|part| part.text), url));
        }
    }
    Some(clean(&text, std::iter::empty()))
}

/// A tag, and the text up to the next one.
struct Part<'a> {
    tag: String,
    attributes: &'a str,
    text: &'a str,
}

/// Takes a page apart, but only as well as the log needs it.
fn parts(page: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = page;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((inside, after)) = after.split_once('>') else { break };
        let (tag, attributes) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
        let tag = tag.to_ascii_lowercase();
        // Those can have anything in them that looks like a tag.
        let end = if tag == "script" || tag == "style" { format!("</{tag}") } else { "<".into() };
        let end = after.find(&end).unwrap_or(after.len());
        let (text, after) = after.split_at(end);
        parts.push(Part { tag, attributes, text });
        rest = after;
    }
    parts
}

/// The first words, without what can be an address or a number of the visitor, or what they asked for.
fn harmless<'a>(texts: impl Iterator<Item = &'a str>, url: &str) -> String {
    let asked = Url::parse(url).map(|url| {
        let pairs = url.query_pairs().map(|(_, value)| value.into_owned());
        let path = url.path_segments().into_iter().flatten().map(str::to_owned);
        pairs.chain(path).collect::<Vec<_>>().join(" ").to_lowercase()
    });
    let asked = asked.unwrap_or_default();
    let fine = |word: &str| {
        let letters = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        let own = letters.len() > 2 && asked.contains(&letters);
        !own && word.len() < 25 && !word.contains(|c: char| c.is_numeric() || "@=:/".contains(c))
    };
    let words = texts.flat_map(str::split_whitespace);
    let words = words.map(|word| if fine(word) { word } else { "*" });
    words.take(MAX_WORDS).collect::<Vec<_>>().join(" ")
}

/// Why a request failed.
pub fn request_error(error: &RequestError) -> String {
    match error {
        // Usually an address.
        RequestError::NotAllowed(what) if what.contains('/') => {
            format!("not allowed: {}", masked_url(what))
        }
        error => format!("{error:?}"),
    }
}

/// How a call ended.
pub fn call_result<T: Summary>(result: &Result<T, CallError>) -> String {
    match result {
        Ok(result) => result.summary(),
        Err(CallError::Site(error)) => format!("failed: {}", site_error(error)),
        Err(error) => format!("failed: {error}"),
    }
}

fn site_error(error: &Error) -> String {
    match error {
        Error::Request(error) => request_error(error),
        error => clean(&format!("{error:?}"), std::iter::empty()),
    }
}

/// What a call found.
pub trait Summary {
    fn summary(&self) -> String;
}

fn page(count: usize, what: &str, next: Option<&String>) -> String {
    format!("{count} {what}, {}", if next.is_some() { "more to load" } else { "the last page" })
}

impl Summary for VideoPage {
    fn summary(&self) -> String {
        page(self.items.len(), "videos", self.next.as_ref())
    }
}

impl Summary for ShortPage {
    fn summary(&self) -> String {
        let with = self.items.iter().filter(|short| short.media.is_some()).count();
        page(self.items.len(), &format!("shorts, {with} with streams"), self.next.as_ref())
    }
}

impl Summary for NichePage {
    fn summary(&self) -> String {
        page(self.items.len(), "niches", self.next.as_ref())
    }
}

impl Summary for Niche {
    fn summary(&self) -> String {
        "a niche".into()
    }
}

impl Summary for CreatorPage {
    fn summary(&self) -> String {
        page(self.items.len(), "creators", self.next.as_ref())
    }
}

impl Summary for CommentPage {
    fn summary(&self) -> String {
        page(self.items.len(), "comments", self.next.as_ref())
    }
}

impl Summary for Video {
    fn summary(&self) -> String {
        match &self.media {
            Ok(media) => format!("a video with {} streams", media.streams.len()),
            Err(error) => format!("a video without streams: {}", site_error(error)),
        }
    }
}

impl Summary for Creator {
    fn summary(&self) -> String {
        "a creator".into()
    }
}

impl Summary for () {
    fn summary(&self) -> String {
        "done".into()
    }
}

/// The size of a library.
impl Summary for u64 {
    fn summary(&self) -> String {
        format!("about {self} videos on the site")
    }
}

impl Summary for Account {
    fn summary(&self) -> String {
        "an account".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Header;

    #[test]
    fn cleans_messages() {
        let clean = |text| clean(text, ["abcd", "1"].into_iter());
        assert_eq!(clean("1 list for abcd"), "1 list for (secret)");
        assert_eq!(clean("a\nWARN b\n"), "a\n    WARN b");
        assert_eq!(clean("\x1b[31mred"), "\\u{1b}[31mred");
        assert_eq!(clean(&"a".repeat(5000)).chars().count(), MAX_MESSAGE + 1);
    }

    #[test]
    fn says_what_a_refusal_looks_like() {
        let page = r#"<title>Stop</title><script src="https://check.test/abc?k=1"></script>
            <script>captcha</script><p>Your VPN 192.0.2.1 at ann@a.test can't see "Ann" here.</p>"#;
        let mut answer = Answer {
            url: String::new(),
            status: 403,
            headers: vec![Header { name: "X-From".into(), value: "192.0.2.1".into() }],
            body: page.into(),
        };
        let refusal = |answer: &Answer, has_login| {
            refusal("https://www.a.test/search?q=ann+b", answer, has_login)
        };
        let start = "refused; signs: captcha, vpn; headers: X-From; \
                     scripts: check.test/*?k, 7 letters; forms: 0, frames: 0";
        assert_eq!(
            refusal(&answer, false).unwrap(),
            format!("{start}; title: Stop; words: Your VPN * at * can't see * here.")
        );
        assert_eq!(refusal(&answer, true).unwrap(), start);
        answer.status = 200;
        assert!(refusal(&answer, false).is_none());
    }

    #[test]
    fn shows_no_whole_addresses() {
        let error = RequestError::NotAllowed("https://evil.test/users/ann?token=abc".into());
        assert_eq!(request_error(&error), "not allowed: evil.test/users/*?token");
        let error = RequestError::NotAllowed("the header Cookie".into());
        assert!(request_error(&error).contains("the header Cookie"));
    }

    #[test]
    fn targets_cannot_pretend_to_be_others() {
        assert_eq!(&*target("a-b"), "curiosa_plugin::a-b");
        assert_eq!(&*target("a::b\n"), "curiosa_plugin::a__b_");
    }
}
