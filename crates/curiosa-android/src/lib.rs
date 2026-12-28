//! The core for the Android app. UniFFI makes Kotlin functions from what is exported here.
//!
//! What the pages show is ready to be shown: small rows, and words. Pages don't get their data as an answer.
//! They ask for something, and later a [`Listener`] says that there is something new to read. The other calls
//! are `async`, and cancelling them in Kotlin cancels them here.

// The code that UniFFI generates for this crate. Nothing else here may be unsafe.
#![allow(unsafe_code)]

mod core;
mod history;
mod known;
mod labels;
mod list;
mod log_file;
#[cfg(any(test, feature = "made-up"))]
mod made_up;
mod run;
mod search;
mod site;
mod watch;

pub use crate::core::{
    Core, Folders, Found, Problem, ProblemKind, Settings, SiteSwitch, VideoCodec,
};
pub use crate::history::{History, HistoryRow, HistoryView};
pub use crate::known::{Person, VideoRow};
pub use crate::labels::{Labels, labels, quality_name, speed_name};
pub use crate::list::{CreatorView, ListKind, ListView, Note, NoteAction, VideoList};
pub use crate::log_file::{Level, log_line, log_text, start_log};
pub use crate::run::Listener;
pub use crate::search::{Choice, Filter, SearchFor};
pub use crate::site::{
    AccountView, Brand, Browser, LoginWay, SettingControl, SettingEntry, SettingOption, SettingRow,
    SiteCookies, SitePage, SiteView, browser,
};
pub use crate::watch::{
    CommentRow, CommentThread, CommentsView, Play, PlayError, QualityChoice, State, Subtitle,
    Watch, WatchView,
};

uniffi::setup_scaffolding!();
