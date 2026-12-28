//! For writing plugins that add a site to Curiosa.
//!
//! A plugin is a type that implements [`Plugin`], passed to [`export!`]. It asks for pages with
//! [`Request`], parses them and returns plain data. It has no files or sockets, doesn't see
//! someone's login, and every call gets a new instance. Only [`remember`] keeps something between calls.
//!
//! ```
//! use curiosa_plugin::*;
//!
//! struct Example;
//!
//! impl Plugin for Example {
//!     type Settings = ();
//!
//!     fn info() -> Info {
//!         Info {
//!             id: "example".into(),
//!             name: "Example".into(),
//!             version: 1,
//!             site_hosts: vec!["www.example.com".into()],
//!             media_hosts: vec!["*.examplecdn.com".into()],
//!             login_values: vec![],
//!             login_addresses: vec![],
//!             token_page: None,
//!             settings: Self::Settings::describe(),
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
//!             liked: None,
//!             view_ticket: None,
//!             niches: vec![],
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
//!
//! # Settings
//!
//! [`Settings`] explains how a plugin gets options that people can change, such as the address of
//! their own server.
//!
//! # Logging
//!
//! The usual macros of the crate [`log`], such as `log::debug!("no list on page {number}")`, write to
//! the app's log. `RUST_LOG=curiosa_plugin::example=debug` shows the messages of the plugin with the
//! ID `example`. The app already logs every call and request, and why a call failed. So what helps is
//! what only the plugin knows, such as which part of a page is missing. [`json_shape`] shows how JSON
//! is built.
//!
//! People share their logs, so leave out names, titles, whole addresses and secrets. Only messages
//! from the plugin's own crate count, because the parsers log a lot, texts of the page included.
//!
//! # Publishing
//!
//! People add the address of your plugin repo to the app, which then installs your plugins and their
//! updates. A plugin repo is a public Git repository on GitHub or GitLab, or a folder on any HTTPS
//! server. It has an `index.json`, and each version of each plugin with its signature.
//!
//! 1. Make a key. Keep a copy of the secret one and its password in a safe place: the app only takes
//!    updates that are signed with the same key, and there is no way to replace a lost one.
//!
//!    ```sh
//!    nix run nixpkgs#minisign -- -G -s ~/.minisign/curiosa-plugins.key -p ~/.minisign/curiosa-plugins.pub
//!    ```
//! 2. Sign your plugins and put them into the checkout of your repo. `--name` is what the repo is called,
//!    and only needed the first time.
//!
//!    ```sh
//!    nix run github:ladysharkyshark/curiosa#publish -- --name "My plugins" path/to/repo example.wasm
//!    ```
//! 3. Look at the changes, commit and push them.
//!
//! For an update, raise [`Info::version`] and do the last two steps again. Published files never
//! change, so a different file with the same version is refused. Keep the old ones: people whose app
//! is older or newer than your last plugin may still need them.

// So that the macros also work in this crate.
extern crate self as curiosa_plugin;

mod settings;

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

pub use bindings::curiosa::plugin::http::{Method, Request, Response};
pub use bindings::curiosa::plugin::types::*;
use bindings::curiosa::plugin::{host, http};
use bindings::exports::curiosa::plugin::site::Guest;
pub use curiosa_plugin_derive::{Choice, Settings};
pub use log;
pub use settings::{Choice, Limits, Server, SettingType, Settings};
#[doc(hidden)]
pub use settings::{choice_kind, read_choice, read_setting};

/// What most functions of a plugin return.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A site.
///
/// Functions for something that the site does not have can be left out. Those that are there have to
/// be listed in [`Info::features`].
pub trait Plugin {
    /// What someone can change about this plugin, or `()`.
    type Settings: Settings;

    /// The values of the settings now. [`info`](Self::info) can't use this, because the app asks for
    /// that first.
    fn settings() -> Self::Settings {
        Self::Settings::read()
    }

    /// What the site is called, where it is, and what it can do. [`Info::settings`] has to be
    /// `Self::Settings::describe()`.
    fn info() -> Info;

    /// Recognises an address that someone pasted.
    fn parse_url(url: &str) -> Option<Link>;

    /// Details and streams of a video. Also called again when the streams' addresses expire.
    fn video(id: String) -> impl Future<Output = Result<Video>>;

    /// Lists for someone who isn't looking for anything yet. If the site is split into sections, such as
    /// one for gay videos, mix them evenly. `cursor` is the `next` of the page before.
    fn home(
        section: HomeSection,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<VideoPage>> {
        unsupported((section, cursor))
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

    /// The videos of all those creators together, the newest first. With it, the app rarely has to ask
    /// for each of them. So every video needs its creator, with the ID that
    /// [`subscriptions`](Self::subscriptions) returns.
    fn new_videos(cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported(cursor)
    }

    /// The videos that they watched on the site, the last one first. For sites where not every list says
    /// so in [`VideoItem::watched`]. The app reads it now and then, and marks these videos wherever they
    /// are.
    fn watch_history(cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported(cursor)
    }

    /// The videos that the site says were made with AI, the newest first. For sites where not every list
    /// says so in [`VideoItem::ai`]. The app reads the first pages now and then, and hides these videos
    /// wherever they are.
    fn ai_videos(cursor: Option<String>) -> impl Future<Output = Result<VideoPage>> {
        unsupported(cursor)
    }

    /// About how many videos the site has. Larger sites get more places in lists with several sites. Only the
    /// number of digits matters much, so a fixed number is fine. Don't load a page of a public site only for
    /// this. Without it, the app assumes a million.
    fn library_size() -> impl Future<Output = Result<u64>> {
        unsupported(())
    }

    /// Short videos, such as those that a site made for phones, in the order in which it would show them.
    /// Without an end if it can. If the site is split into sections, mix them evenly. Leave out
    /// horizontal videos, which would be tiny between the others.
    ///
    /// Someone goes from one to the next quickly. So if the list has the streams, put them into
    /// [`Short::media`], or else the app has to call [`video`](Self::video) for each of them.
    ///
    /// Only gets a source other than [`ShortsSource::Everything`] if [`Info::features`] has
    /// [`Features::NICHES`] or [`Features::CREATOR_SHORTS`]. The app mixes some of those lists, so shorter
    /// pages are better there, such as 40 videos.
    fn shorts(
        source: ShortsSource,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<ShortPage>> {
        unsupported((source, cursor))
    }

    /// Niches that fit the words, or all of them, those with the most members first.
    fn niches(
        words: Option<String>,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<NichePage>> {
        unsupported((words, cursor))
    }

    /// Details of a niche.
    fn niche(id: String) -> impl Future<Output = Result<Niche>> {
        unsupported(id)
    }

    /// The niches that they follow on the site.
    fn followed_niches(cursor: Option<String>) -> impl Future<Output = Result<NichePage>> {
        unsupported(cursor)
    }

    /// Tells the site how far they watched a video, in seconds. The app calls it while it plays and at
    /// the end, if they turned that on.
    fn report_watched(
        video: String,
        position: u32,
        duration: Option<u32>,
    ) -> impl Future<Output = Result<()>> {
        unsupported((video, position, duration))
    }

    /// Tells the site that they watch a video, so that it counts as a view. The app calls it once each time
    /// that someone opens a video, after 10 seconds of playing, if they turned that on.
    ///
    /// `ticket` is the [`Video::view_ticket`] or [`Short::view_ticket`] that this plugin returned, such as an
    /// address that the site made for this visit. The app forgets it when it closes, and then it is `None`.
    fn report_view(video: String, ticket: Option<String>) -> impl Future<Output = Result<()>> {
        unsupported((video, ticket))
    }

    /// Likes a video, as the button on the site does, or takes that back, if they turned that on. If
    /// pressing the button again would do the opposite, find out first how it is.
    fn set_liked(video: String, liked: bool) -> impl Future<Output = Result<()>> {
        unsupported((video, liked))
    }

    /// Follows a creator or niche on the site, or stops that, if they turned that on. Does nothing if it is like
    /// that already.
    fn set_subscribed(target: FollowTarget, subscribed: bool) -> impl Future<Output = Result<()>> {
        unsupported((target, subscribed))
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
            impl $crate::Crate for $plugin {
                const NAME: &'static str = env!("CARGO_CRATE_NAME");
            }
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

/// The name of the crate with the plugin, which only [`export!`] knows.
#[doc(hidden)]
pub trait Crate {
    const NAME: &'static str;
}

/// Passes the messages of this crate on to the app.
struct Logger(&'static str);

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        let rest = metadata.target().strip_prefix(self.0);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            log::Level::Trace => host::Level::Trace,
            log::Level::Debug => host::Level::Debug,
            log::Level::Info => host::Level::Info,
            log::Level::Warn => host::Level::Warn,
            log::Level::Error => host::Level::Error,
        };
        host::log(level, &record.args().to_string());
    }

    fn flush(&self) {}
}

/// Comes first in every call, because each one has an instance of its own.
fn start<P: Crate>() {
    // Otherwise a panic would not say why.
    std::panic::set_hook(Box::new(|info| host::log(host::Level::Error, &info.to_string())));
    let level = match host::log_level() {
        None => log::LevelFilter::Off,
        Some(host::Level::Trace) => log::LevelFilter::Trace,
        Some(host::Level::Debug) => log::LevelFilter::Debug,
        Some(host::Level::Info) => log::LevelFilter::Info,
        Some(host::Level::Warn) => log::LevelFilter::Warn,
        Some(host::Level::Error) => log::LevelFilter::Error,
    };
    // Only fails if the plugin has its own.
    if log::set_logger(Box::leak(Box::new(Logger(P::NAME)))).is_ok() {
        log::set_max_level(level);
    }
}

impl<P: Plugin + Crate> Guest for Adapter<P> {
    fn get_info() -> Info {
        start::<P>();
        P::info()
    }

    fn parse_url(url: String) -> Option<Link> {
        start::<P>();
        P::parse_url(&url)
    }

    async fn home(section: HomeSection, cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::home(section, cursor).await
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::search(query, cursor).await
    }

    async fn get_video(id: String) -> Result<Video> {
        start::<P>();
        P::video(id).await
    }

    async fn get_creator(id: String) -> Result<Creator> {
        start::<P>();
        P::creator(id).await
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::creator_videos(id, cursor).await
    }

    async fn comments(video: String, cursor: Option<String>) -> Result<CommentPage> {
        start::<P>();
        P::comments(video, cursor).await
    }

    async fn get_account() -> Result<Account> {
        start::<P>();
        P::account().await
    }

    async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::favourites(cursor).await
    }

    async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
        start::<P>();
        P::subscriptions(cursor).await
    }

    async fn new_videos(cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::new_videos(cursor).await
    }

    async fn watch_history(cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::watch_history(cursor).await
    }

    async fn ai_videos(cursor: Option<String>) -> Result<VideoPage> {
        start::<P>();
        P::ai_videos(cursor).await
    }

    async fn library_size() -> Result<u64> {
        start::<P>();
        P::library_size().await
    }

    async fn shorts(source: ShortsSource, cursor: Option<String>) -> Result<ShortPage> {
        start::<P>();
        P::shorts(source, cursor).await
    }

    async fn niches(words: Option<String>, cursor: Option<String>) -> Result<NichePage> {
        start::<P>();
        P::niches(words, cursor).await
    }

    async fn get_niche(id: String) -> Result<Niche> {
        start::<P>();
        P::niche(id).await
    }

    async fn followed_niches(cursor: Option<String>) -> Result<NichePage> {
        start::<P>();
        P::followed_niches(cursor).await
    }

    async fn report_watched(video: String, position: u32, duration: Option<u32>) -> Result<()> {
        start::<P>();
        P::report_watched(video, position, duration).await
    }

    async fn report_view(video: String, ticket: Option<String>) -> Result<()> {
        start::<P>();
        P::report_view(video, ticket).await
    }

    async fn set_liked(video: String, liked: bool) -> Result<()> {
        start::<P>();
        P::set_liked(video, liked).await
    }

    async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
        start::<P>();
        P::set_subscribed(target, subscribed).await
    }
}

/// The time, for sites that say "3 days ago". `std::time` does not work in a plugin.
pub fn now() -> Timestamp {
    host::now()
}

/// Keeps a value for later calls, such as a token that every visitor gets. At most for so many seconds,
/// and never longer than the app runs. It can be gone earlier.
///
/// There is space for 16 names of up to 32 bytes, with values of up to 8000 bytes. Calls with
/// someone's login have values of their own, which are gone once they log out.
pub fn remember(name: &str, value: &str, seconds: u32) {
    host::remember(name, value, seconds);
}

/// What [`remember`] kept under this name.
pub fn recall(name: &str) -> Option<String> {
    host::recall(name)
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

    /// A request that sends nothing but its address, as scripts of sites do for a like, for example.
    pub fn post(url: impl Into<String>) -> Self {
        Self { method: Method::Post, ..Self::get(url) }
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

/// Whether someone is logged in to the site. If so, the app sends their cookies or token with every
/// request of this call, except for [`Request::without_login`]. Plugins only see those that they name in [`Info::login_values`].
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
            animation: None,
            duration: None,
            height: None,
            views: None,
            rating: None,
            uploaded: None,
            creator: None,
            watched: None,
            ai: false,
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

/// How JSON is built, for the log: its keys, and the kinds of their values, but no texts or numbers.
///
/// ```
/// let json = serde_json::json!({ "name": "Ann", "videos": [{ "id": 7 }], "url": null });
/// let shape = "{name: text, url: null, videos: [1 of {id: number}]}";
/// assert_eq!(curiosa_plugin::json_shape(&json), shape);
/// ```
pub fn json_shape(json: &serde_json::Value) -> String {
    /// Enough to see what changed.
    const MAX: usize = 1500;
    fn add(json: &serde_json::Value, depth: usize, shape: &mut String) {
        use serde_json::Value;
        match json {
            Value::Null => *shape += "null",
            Value::Bool(value) => *shape += &value.to_string(),
            Value::Number(_) => *shape += "number",
            Value::String(text) if text.is_empty() => *shape += "empty text",
            Value::String(_) => *shape += "text",
            Value::Array(items) if items.is_empty() => *shape += "[]",
            Value::Object(map) if map.is_empty() => *shape += "{}",
            Value::Array(_) if depth == 0 => *shape += "[…]",
            Value::Object(_) if depth == 0 => *shape += "{…}",
            Value::Array(items) => {
                *shape += &format!("[{} of ", items.len());
                add(&items[0], depth - 1, shape);
                shape.push(']');
            }
            Value::Object(map) => {
                for (index, (key, value)) in map.iter().enumerate() {
                    *shape += if index == 0 { "{" } else { ", " };
                    if shape.len() > MAX {
                        shape.push('…');
                        break;
                    }
                    // A long one or a number is more likely an ID.
                    let id = key.len() > 40 || key.bytes().any(|byte| byte.is_ascii_digit());
                    *shape += if id { "*" } else { key };
                    *shape += ": ";
                    add(value, depth - 1, shape);
                }
                shape.push('}');
            }
        }
    }
    let mut shape = String::new();
    add(json, 3, &mut shape);
    shape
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
