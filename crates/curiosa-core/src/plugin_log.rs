//! What the log says about a plugin's calls and requests. It has no names, titles, whole addresses or
//! secrets, because people share it.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::http::Response;
use crate::masked::masked_url;
use crate::plugin::CallError;
use crate::plugin::bindings::curiosa::plugin::host::Level;
use crate::types::{
    Account, CommentPage, Creator, CreatorPage, Error, Method, RequestError, Video, VideoPage,
};

/// For each call. So a plugin can't fill the disk.
const MAX_MESSAGES: u32 = 1000;
/// In characters.
const MAX_MESSAGE: usize = 4000;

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
        };
        let login = if anonymous { " without login" } else { "" };
        let url = masked_url(url);
        self.timed(format!("#{}.{number} {method} {url}{login}", self.number))
    }

    fn timed(&self, what: String) -> Timed {
        Timed { target: self.target.clone(), what, start: Instant::now(), done: false }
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

    #[test]
    fn cleans_messages() {
        let clean = |text| clean(text, ["abcd", "1"].into_iter());
        assert_eq!(clean("1 list for abcd"), "1 list for (secret)");
        assert_eq!(clean("a\nWARN b\n"), "a\n    WARN b");
        assert_eq!(clean("\x1b[31mred"), "\\u{1b}[31mred");
        assert_eq!(clean(&"a".repeat(5000)).chars().count(), MAX_MESSAGE + 1);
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
