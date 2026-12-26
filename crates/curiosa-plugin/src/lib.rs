//! For writing plugins that add a site to Curiosa.
//!
//! A plugin is a type that implements [`Plugin`], passed to [`export!`]. It asks for pages with
//! [`Request`], parses them and returns plain data. It has no files or sockets, doesn't see
//! someone's login, and every call gets a new instance, so it can't keep anything between calls.
//!
//! ```
//! use curiosa_plugin::*;
//!
//! struct Example;
//!
//! impl Plugin for Example {
//!     fn info() -> Info {
//!         Info {
//!             id: "example".into(),
//!             name: "Example".into(),
//!             site_hosts: vec!["www.example.com".into()],
//!             media_hosts: vec!["*.examplecdn.com".into()],
//!             login_values: vec![],
//!             features: Features::empty(),
//!             sorts: vec![],
//!             filters: vec![],
//!         }
//!     }
//!
//!     fn parse_url(url: &str) -> Option<Link> {
//!         let id = url.strip_prefix("https://www.example.com/watch/")?;
//!         Some(Link::Video(id.into()))
//!     }
//!
//!     async fn video(id: String) -> Result<Video> {
//!         let url = format!("https://www.example.com/watch/{id}");
//!         let page = Request::get(&url).send().await?.text();
//!         let (_, title) = page.split_once("<h1>").or_changed("no title")?;
//!         let (title, _) = title.split_once("</h1>").or_changed("no end of the title")?;
//!         Ok(Video {
//!             item: VideoItem::new(id, title),
//!             url,
//!             description: None,
//!             performers: vec![],
//!             tags: vec![],
//!             related: vec![],
//!             media: Err(Error::PremiumRequired),
//!         })
//!     }
//! }
//!
//! curiosa_plugin::export!(Example);
//! # fn main() {}
//! ```
//!
//! Build it for `wasm32-unknown-unknown` with the linker `wasm-component-ld`, which comes with Rust.
//! Other targets import parts of WASI, and the app refuses those.
//!
//! Keep the parsing in functions of their own, so that ordinary tests can run them on saved pages.
//! Outside of WebAssembly, sending a request panics.

/// Generated from `wit/plugin.wit`.
#[doc(hidden)]
#[allow(missing_docs, unsafe_code, clippy::undocumented_unsafe_blocks)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "plugin",
        additional_derives: [PartialEq],
        default_bindings_module: "curiosa_plugin::bindings",
        export_macro_name: "export_site",
        pub_export_macro: true,
    });
}

pub use bindings::curiosa::plugin::host::Level;
pub use bindings::curiosa::plugin::http::{Method, Request, Response};
pub use bindings::curiosa::plugin::types::*;
use bindings::curiosa::plugin::{host, http};
use bindings::exports::curiosa::plugin::site::Guest;

/// What most functions of a plugin return.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A site.
///
/// Functions for something that the site does not have can be left out. Those that are there have to
/// be listed in [`Info::features`].
pub trait Plugin {
    /// What the site is called, where it is, and what it can do.
    fn info() -> Info;

    /// Recognises an address that someone pasted.
    fn parse_url(url: &str) -> Option<Link>;

    /// Details and streams of a video. Also called again when the streams' addresses expire.
    fn video(id: String) -> impl Future<Output = Result<Video>>;

    /// What the site shows first. `cursor` is the `next` of the page before.
    fn home(cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported(cursor)
    }

    /// Searches the whole site, also if the site splits it into sections.
    fn search(query: Query, cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported((query, cursor))
    }

    /// Details of a creator.
    fn creator(id: String) -> impl Future<Output = Result<Creator>> {
        unsupported(id)
    }

    /// A creator's videos, newest first.
    fn creator_videos(
        id: String,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<VideoPage>> {
        unsupported((id, cursor))
    }

    /// Comments on a video.
    fn comments(
        video: String,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<CommentPage>> {
        unsupported((video, cursor))
    }

    /// Who is logged in, or [`Error::LoginRequired`] if the site doesn't accept the login. This is
    /// how the app finds out whether a login works.
    fn account() -> impl Future<Output = Result<Account>> {
        unsupported(())
    }

    /// The videos that they saved on the site, the last one first.
    fn favourites(cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported(cursor)
    }

    /// The creators that they follow on the site.
    fn subscriptions(cursor: Option<String>) -> impl Future<Output = Result<CreatorPage>> {
        unsupported(cursor)
    }
}

async fn unsupported<T>(_: impl Sized) -> Result<T> {
    Err(Error::Unsupported)
}

/// Makes a type that implements [`Plugin`] the plugin that this crate builds.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        #[cfg(target_family = "wasm")]
        #[allow(unsafe_code)]
        const _: () = {
            type Site = $crate::Adapter<$plugin>;
    $crate::bindings::export_site!(Site with_types_in $crate::bindings);
        };
        // Elsewhere, so that the plugin does not count as unused.
        #[cfg(not(target_family = "wasm"))]
        const _: fn() -> $crate::Info = <$plugin as $crate::Plugin>::info;
    };
}

#[doc(hidden)]
pub struct Adapter<P>(std::marker::PhantomData<P>);

/// Otherwise a panic would not say why.
fn log_panics() {
    std::panic::set_hook(Box::new(|info| log(Level::Error, &info.to_string())));
}

impl<P: Plugin> Guest for Adapter<P> {
    fn get_info() -> Info {
        log_panics();
        P::info()
    }

    fn parse_url(url: String) -> Option<Link> {
        log_panics();
        P::parse_url(&url)
    }

    async fn home(cursor: Option<String>) -> Result<VideoPage> {
        log_panics();
        P::home(cursor).await
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        log_panics();
        P::search(query, cursor).await
    }

    async fn get_video(id: String) -> Result<Video> {
        log_panics();
        P::video(id).await
    }

    async fn get_creator(id: String) -> Result<Creator> {
        log_panics();
        P::creator(id).await
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        log_panics();
        P::creator_videos(id, cursor).await
    }

    async fn comments(video: String, cursor: Option<String>) -> Result<CommentPage> {
        log_panics();
        P::comments(video, cursor).await
    }

    async fn get_account() -> Result<Account> {
        log_panics();
        P::account().await
    }

    async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
        log_panics();
        P::favourites(cursor).await
    }

    async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
        log_panics();
        P::subscriptions(cursor).await
    }
}

/// Writes a line to the app's log.
pub fn log(level: Level, message: &str) {
    host::log(level, message);
}

/// The time, for sites that say "3 days ago". `std::time` does not work in a plugin.
pub fn now() -> Timestamp {
    host::now()
}

impl Request {
    /// A request for a page.
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: vec![],
            body: vec![],
            anonymous: false,
        }
    }

    /// Adds a header. The app already sends those of a browser.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push(Header { name: name.into(), value: value.into() });
        self
    }

    /// Leaves out someone's login, for pages that say less with it. Such requests share their cookies
    /// with each other, but not with the rest of the call.
    pub fn without_login(mut self) -> Self {
        self.anonymous = true;
        self
    }

    /// A request that sends JSON.
    pub fn post_json(url: impl Into<String>, json: &serde_json::Value) -> Self {
        let body = json.to_string().into_bytes();
        Self { method: Method::Post, url: url.into(), headers: vec![], body, anonymous: false }
            .header("Content-Type", "application/json")
    }

    /// Sends it, and turns a status that isn't a success into an error.
    pub async fn send(self) -> Result<Response> {
        let response = self.send_any().await?;
        match response.status {
            200..=299 => Ok(response),
            404 | 410 => Err(Error::NotFound),
            status => Err(RequestError::Status(status).into()),
        }
    }
}

impl Request {
    /// Sends it, and returns the answer whatever its status is.
    pub async fn send_any(self) -> Result<Response> {
        Ok(http::send(self).await?)
    }
}

/// Sets a cookie for a site until this call ends, for sites whose scripts do that. The app takes care
/// of the cookies in answers itself.
pub fn set_cookie(url: &str, name: &str, value: &str) -> Result<()> {
    Ok(http::set_cookie(url, name, value)?)
}

/// Whether someone is logged in to the site. If so, the app sends their cookies with every request of
/// this call, except for [`Request::without_login`]. Plugins only see those that they name in [`Info::login_values`].
pub fn logged_in() -> bool {
    http::logged_in()
}

/// The value of a cookie of someone's login, if [`Info::login_values`] names it.
pub fn login_value(name: &str) -> Option<String> {
    http::login_value(name)
}

/// Encodes text for the part of an address after the `?`.
pub fn encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b' ' => encoded.push('+'),
            b'-' | b'_' | b'.' | b'~' => encoded.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => encoded.push(byte.into()),
            _ => encoded += &format!("%{byte:02X}"),
        }
    }
    encoded
}

impl Response {
    /// The body as text. Bytes that aren't UTF-8 are replaced.
    pub fn text(self) -> String {
        String::from_utf8(self.body)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
    }
}

impl VideoItem {
    /// A row that only has a title. Fill in the rest with `..VideoItem::new(id, title)`.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            thumbnail: None,
            preview: None,
            duration: None,
            height: None,
            views: None,
            rating: None,
            uploaded: None,
            creator: None,
        }
    }
}

impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        Self::Request(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::SiteChanged(format!("unexpected JSON: {error}"))
    }
}

/// For things that a page always has, unless the site changed.
pub trait OrChanged<T> {
    /// Turns a missing value into [`Error::SiteChanged`].
    fn or_changed(self, what: &str) -> Result<T>;
}

impl<T> OrChanged<T> for Option<T> {
    fn or_changed(self, what: &str) -> Result<T> {
        self.ok_or_else(|| Error::SiteChanged(what.into()))
    }
}

/// Mixes lists by taking one from each in turn. For sites that split their videos into sections.
pub fn interleave<T>(lists: impl IntoIterator<Item = Vec<T>>) -> Vec<T> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut all = Vec::new();
    while !lists.is_empty() {
        lists.retain_mut(|list| list.next().map(|item| all.push(item)).is_some());
    }
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_text() {
        assert_eq!(super::encode("a b&c=é"), "a+b%26c%3D%C3%A9");
    }

    #[test]
    fn interleaves_lists_of_any_length() {
        assert_eq!(
            super::interleave([vec![1, 4, 6], vec![], vec![2], vec![3, 5]]),
            [1, 2, 3, 4, 5, 6]
        );
    }
}
