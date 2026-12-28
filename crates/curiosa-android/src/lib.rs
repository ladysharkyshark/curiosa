//! The core for the Android app. UniFFI makes Kotlin functions from what is exported here.
//!
//! What the pages show is ready to be shown: small rows, and words. Pages don't get their data as an answer.
//! They ask for something, and later a [`Listener`] says that there is something new to read. The other calls
//! are `async`, and cancelling them in Kotlin cancels them here.

// The code that UniFFI generates for this crate. Nothing else here may be unsafe.
#![allow(unsafe_code)]

mod core;
mod downloads;
mod history;
mod keep;
mod known;
mod labels;
mod list;
mod log_file;
#[cfg(any(test, feature = "made-up"))]
mod made_up;
#[cfg(feature = "made-up")]
mod made_up_repo;
mod niches;
mod playlists;
mod plugins;
mod run;
mod search;
mod shorts;
mod site;
mod subscriptions;
mod watch;

pub use crate::core::{
    Core, Folders, Found, Problem, ProblemKind, Settings, SiteSwitch, VideoCodec,
};
pub use crate::downloads::{DownloadButton, DownloadRow, Downloads, Stage};
pub use crate::history::{History, HistoryRow, HistoryView};
pub use crate::keep::{export_not_written, import_not_read};
pub use crate::known::{Person, Preview, VideoRow};
pub use crate::labels::{
    Labels, automatic_now, downloads_running, labels, quality_name, speed_name,
};
pub use crate::list::{
    CreatorView, HomeTab, ListKind, ListView, LoginHint, NicheView, Note, NoteAction, SiteButton,
    Unfinished, VideoList,
};
pub use crate::log_file::{Level, log_line, log_text, start_log};
pub use crate::niches::{NicheRow, NicheSearch, NichesView};
pub use crate::playlists::{PlaylistChoice, PlaylistLine, PlaylistPage, PlaylistRow, PlaylistView};
pub use crate::plugins::{
    InstallQuestion, OfferRow, PluginPlace, PluginRow, PluginUpdate, PluginWords, Plugins,
    PluginsView, RepoRow,
};
pub use crate::run::Listener;
pub use crate::search::{Choice, Filter, SearchFor};
pub use crate::shorts::{ShortsList, ShortsView};
pub use crate::site::{
    AccountView, Brand, Browser, LoginWay, SettingControl, SettingEntry, SettingOption, SettingRow,
    SiteCookies, SitePage, SiteView, browser,
};
pub use crate::subscriptions::{Followed, NewRow, Subscriptions, SubscriptionsView};
pub use crate::watch::{
    CommentRow, CommentThread, CommentsView, Play, PlayError, QualityChoice, State, Subtitle,
    Watch, WatchView,
};

uniffi::setup_scaffolding!();
