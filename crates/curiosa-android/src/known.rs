//! The videos that Kotlin has seen. It only gets what a row shows, and names a video by its site and ID.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use curiosa_core::types::{CreatorItem, VideoItem};
use curiosa_core::{Core, Seen, SiteVideo, words};

/// A video in a list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct VideoRow {
    /// The ID of the site.
    pub site: String,
    /// The video's ID there.
    pub id: String,
    /// What it is called.
    pub title: String,
    /// Who made it, and which site it is on.
    pub facts: String,
    /// Such as `14:08`.
    pub length: Option<String>,
    /// Whether someone watched it, here or on the site.
    pub watched: bool,
    /// Whether [`Core::preview`](crate::Core::preview) has something.
    pub has_preview: bool,
}

/// A bit of a video, to play in a list without sound.
#[derive(Clone, uniffi::Enum)]
pub enum Preview {
    /// A short video. Don't log it, for the same reasons as [`Play`](crate::Play).
    Video {
        /// Where it is.
        url: String,
        /// To send with the request.
        headers: HashMap<String, String>,
        /// The value of the header `Authorization`. If there is one, redirects must not be followed.
        login: Option<String>,
    },
    /// An animated picture.
    Picture {
        /// The file.
        bytes: Vec<u8>,
    },
}

/// A creator to open.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Person {
    /// The ID of the site.
    pub site: String,
    /// The creator's ID there.
    pub id: String,
    /// What they are called.
    pub name: String,
}

impl Person {
    pub(crate) fn new(site: &str, creator: &CreatorItem) -> Self {
        Self { site: site.into(), id: creator.id.clone(), name: creator.name.clone() }
    }
}

/// Everything about the videos in rows, for as long as the app runs.
#[derive(Default)]
pub struct Known(Mutex<HashMap<(String, String), Arc<SiteVideo>>>);

impl Known {
    /// Remembers a video that a site just showed.
    pub fn add(&self, video: &Arc<SiteVideo>) {
        self.lock().insert(key(video), video.clone());
    }

    /// Remembers a video of the library, unless a site showed it, because its answer has more.
    pub fn add_from_library(&self, video: &Arc<SiteVideo>) {
        self.lock().entry(key(video)).or_insert_with(|| video.clone());
    }

    pub fn get(&self, site: &str, id: &str) -> Option<Arc<SiteVideo>> {
        self.lock().get(&(site.into(), id.into())).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Arc<SiteVideo>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn key(video: &SiteVideo) -> (String, String) {
    (video.site.clone(), video.item.id.clone())
}

/// Makes rows from videos.
pub struct Rows {
    seen: Seen,
    names: HashMap<String, String>,
    previews: bool,
}

impl Rows {
    pub fn new(core: &Core) -> Self {
        let names = core.sites().into_iter().map(|site| {
            let info = site.info();
            (info.id.clone(), info.name.clone())
        });
        let seen = crate::run::log_problem(core.library().seen()).unwrap_or_default();
        Self { seen, names: names.collect(), previews: core.library().settings().previews() }
    }

    pub fn row(&self, video: &SiteVideo) -> VideoRow {
        let SiteVideo { site, item } = video;
        let on_site = item.watched.is_some_and(|watched| watched.finished);
        VideoRow {
            site: site.clone(),
            id: item.id.clone(),
            title: item.title.clone(),
            facts: self.facts(site, item),
            length: item
                .duration
                .map(|seconds| words::time(std::time::Duration::from_secs(u64::from(seconds)))),
            watched: on_site || self.seen.has(video),
            has_preview: self.previews && (item.preview.is_some() || item.animation.is_some()),
        }
    }

    fn facts(&self, site: &str, item: &VideoItem) -> String {
        let site = self.names.get(site).map_or(site, String::as_str);
        let creator = item.creator.as_ref().map(|creator| creator.name.as_str());
        creator.into_iter().chain([site]).collect::<Vec<_>>().join(", ")
    }
}
