//! Everything in Curiosa that is not user interface, for all apps: the sites and their plugins, and
//! what someone keeps on this device.
//!
//! ```no_run
//! use std::path::Path;
//!
//! use curiosa_core::types::HomeSection;
//! use curiosa_core::{Core, Library, Setup, What};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let library = Library::open(Path::new("/home/me/.local/share/curiosa/library.db"))?;
//! let bundled = Some("/usr/lib/curiosa/plugins".into());
//! let core = Core::load(Setup { bundled, ..Setup::default() }, library).await?;
//! let mut feed = core.feed(What::Home(HomeSection::Recommended));
//! for request in feed.more() {
//!     let site = request.site.clone();
//!     let page = core.page(feed.what(), request).await;
//!     feed.loaded(&site, page.map_err(Into::into), true);
//! }
//! for video in feed.videos() {
//!     println!("{}: {}", core.site_name(&video.site), video.item.title);
//! }
//! # Ok(())
//! # }
//! ```

mod accounts;
mod adaptive;
mod answers;
#[cfg(target_os = "linux")]
mod browsers;
mod checks;
mod chromium;
mod comments;
mod core;
mod download;
mod feed;
mod firefox;
mod hosts;
mod http;
mod intro;
mod l10n;
mod library;
mod masked;
mod niches;
mod playback;
mod plugin;
mod plugin_log;
mod plugin_settings;
mod plugins;
pub mod project;
mod repo;
pub mod search;
mod sends;
mod shorts;
mod site;
mod stream;
#[cfg(test)]
mod testing;
mod trace;
pub mod words;

pub use accounts::{Copied, LoginError};
#[cfg(target_os = "linux")]
pub use browsers::{InstalledBrowser, installed_browsers};
pub use checks::{CHECK, CHECK_AGAIN, CHECK_NOW, Checked, Look};
pub use chromium::{CHROME_USER_AGENT, chrome_brands};
pub use comments::{Comments, Thread};
pub use core::{Core, StartError};
pub use download::DownloadChanges;
pub use feed::{Feed, FeedState, PageRequest, What};
pub use firefox::USER_AGENT;
pub use http::{Body, Browser, Cookie, Cookies, Engine, Fetch, Request, Response};
pub use intro::Sound as IntroSound;
pub use l10n::{L10n, L10nLanguage, NewOfSubscriptions, l10n};
pub use library::{
    Cursor, Download, DownloadId, DownloadState, HidingList, Imported, Library, LibraryError,
    Login, NewVideo, Page, Playlist, PlaylistId, PlaylistVideo, Progress, Seen, Settings, Share,
    Subscription, Watched,
};
pub use masked::masked_url;
pub use niches::NicheList;
pub use playback::{Playback, Source};
pub use plugin::{CallError, LoadError, Plugin, Runtime};
pub use plugin_settings::{PluginSetting, SettingError, SettingValue, SettingValues};
pub use plugins::{
    Blocked, InstalledPlugin, OfferedPlugin, PluginChanges, PluginRepo, PluginSource, Plugins,
    PreparedPlugin, RepoError, Setup, WaitingUpdate,
};
pub use repo::{
    API, AddressError, INDEX_FILE, INDEX_FORMAT, Index, IndexError, IndexPlugin, MAX_INDEX,
    MAX_PLUGIN, OWN_KEY, OWN_REPO, PluginError, Release, RepoAddress, file_name, is_id,
};
pub use search::{Criterion, Search};
pub use shorts::{ShortDetails, Shorts};
pub use site::{Answer, Site, SiteCreator, SiteNiche, SiteVideo};
pub use stream::{QualityChoice, best_stream, quality_menu};

/// The data that plugins return.
pub mod types {
    pub use crate::plugin::bindings::curiosa::plugin::http::Method;
    pub use crate::plugin::bindings::curiosa::plugin::types::*;
}
