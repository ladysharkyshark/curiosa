//! The playlists, and the page of one of them.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::{
    Cursor, HidingList, LibraryError, Playlist, PlaylistId, PlaylistVideo, SiteVideo, What, l10n,
    words,
};

use crate::core::{Core, Problem};
use crate::known::{Known, Rows, VideoRow};
use crate::run::{changed_rows, log_problem};

/// A playlist in the list of them.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaylistRow {
    /// For [`Core::playlist`].
    pub id: i64,
    /// What it is called.
    pub name: String,
    /// How many videos it has, and how long they are together.
    pub facts: String,
    /// Its first video, for the picture.
    pub first: Option<VideoRow>,
}

/// Everything that is new in a playlist since the last time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct PlaylistView {
    /// What it is called.
    pub name: String,
    /// How many videos it has, and how long they are together.
    pub facts: String,
    /// How many rows at the start are the same as the last time.
    pub same: u32,
    /// The rows after those.
    pub rows: Vec<PlaylistLine>,
    /// Whether to call [`PlaylistPage::more`] when someone gets close to the end.
    pub waits: bool,
    /// Says how many are hidden, because they were made with AI.
    pub hidden: Option<String>,
    /// Whether someone made it, so that it can be renamed and deleted.
    pub is_own: bool,
}

/// A video in a playlist.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaylistLine {
    /// Which one.
    pub video: VideoRow,
    /// Says that the site no longer has it.
    pub gone: Option<String>,
}

/// The page of a playlist.
#[derive(uniffi::Object)]
pub struct PlaylistPage {
    core: curiosa_core::Core,
    known: Arc<Known>,
    downloads: PathBuf,
    id: PlaylistId,
    state: Mutex<PageState>,
}

#[derive(Default)]
struct PageState {
    rows: Vec<PlaylistVideo>,
    next: Option<Cursor>,
    sent: Vec<PlaylistLine>,
}

#[uniffi::export]
impl Core {
    /// All playlists. The one for later is the first.
    pub fn playlists(&self) -> Vec<PlaylistRow> {
        let playlists = log_problem(self.core.library().playlists()).unwrap_or_default();
        let maker = Rows::new(&self.core);
        let rows = playlists.into_iter().map(|playlist| PlaylistRow {
            id: playlist.id.0,
            facts: facts(&playlist),
            first: playlist.first.map(|video| {
                let video = Arc::new(video);
                self.known.add_from_library(&video);
                maker.row(&video)
            }),
            name: playlist.name,
        });
        rows.collect()
    }

    /// Whether a site has favorites of someone who is logged in.
    pub fn has_favorites(&self) -> bool {
        self.core.feed(What::Favourites).sites().next().is_some()
    }

    /// Makes an empty playlist, and returns its ID.
    pub fn create_playlist(&self, name: String) -> Result<i64, Problem> {
        Ok(self.core.library().create_playlist(name.trim())?.0)
    }

    /// Reads the start of a playlist.
    pub fn playlist(&self, id: i64) -> Arc<PlaylistPage> {
        let page = PlaylistPage {
            core: self.core.clone(),
            known: self.known.clone(),
            downloads: self.downloads.clone(),
            id: PlaylistId(id),
            state: Mutex::default(),
        };
        page.refresh();
        Arc::new(page)
    }
}

fn facts(playlist: &Playlist) -> String {
    let videos = l10n().playlist_videos(playlist.videos);
    if playlist.length.is_zero() {
        videos
    } else {
        format!("{videos}, {}", words::length(playlist.length))
    }
}

#[uniffi::export]
impl PlaylistPage {
    /// Everything that is new. Only one caller can read it.
    pub fn read(&self) -> PlaylistView {
        let maker = Rows::new(&self.core);
        let library = self.core.library();
        let playlists = log_problem(library.playlists()).unwrap_or_default();
        let playlist = playlists.into_iter().find(|playlist| playlist.id == self.id);
        let hidden = log_problem(library.hidden_in(HidingList::Playlist(self.id))).unwrap_or(0);
        let mut state = self.state();
        let rows = state.rows.iter().map(|PlaylistVideo { video, gone }| {
            let video = Arc::new(video.clone());
            self.known.add_from_library(&video);
            PlaylistLine { video: maker.row(&video), gone: gone.then(|| l10n().gone_from_site()) }
        });
        let rows = rows.collect();
        let (same, rows) = changed_rows(&mut state.sent, rows);
        PlaylistView {
            facts: playlist.as_ref().map(facts).unwrap_or_default(),
            name: playlist.map(|playlist| playlist.name).unwrap_or_default(),
            same,
            rows,
            waits: state.next.is_some(),
            hidden: words::hidden_ai(hidden as usize),
            is_own: self.id != PlaylistId::WATCH_LATER,
        }
    }

    /// Reads it again, at least as much as there was.
    pub fn refresh(&self) {
        let mut state = self.state();
        let count = state.rows.len();
        state.rows.clear();
        state.next = None;
        self.load(&mut state);
        while state.rows.len() < count && state.next.is_some() {
            self.load(&mut state);
        }
    }

    /// Reads more of it.
    pub fn more(&self) {
        let mut state = self.state();
        if state.next.is_some() {
            self.load(&mut state);
        }
    }

    /// Takes a video out.
    pub fn remove(&self, site: String, id: String) -> Result<(), Problem> {
        self.core.library().remove_from_playlist(self.id, &site, &id)?;
        self.refresh();
        Ok(())
    }

    /// Moves a video, so that `place` others are before it.
    pub fn move_to(&self, site: String, id: String, place: u32) -> Result<(), Problem> {
        self.core.library().move_in_playlist(self.id, &site, &id, place as usize)?;
        self.refresh();
        Ok(())
    }

    /// Gives it another name.
    pub fn rename(&self, name: String) -> Result<(), Problem> {
        Ok(self.core.library().rename_playlist(self.id, name.trim())?)
    }

    /// Deletes it. The page has to close then.
    pub fn delete(&self) -> Result<(), Problem> {
        Ok(self.core.library().delete_playlist(self.id)?)
    }

    /// All videos that the sites still have, to play them one after the other.
    pub fn videos(&self) -> Vec<VideoRow> {
        let maker = Rows::new(&self.core);
        self.all().iter().map(|video| maker.row(video)).collect()
    }

    /// Downloads all of them.
    pub fn download_all(&self) -> Result<(), Problem> {
        // The first one also comes first in the queue.
        for video in self.all() {
            self.core.download(&video, &self.downloads)?;
        }
        Ok(())
    }
}

impl PlaylistPage {
    fn state(&self) -> MutexGuard<'_, PageState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self, state: &mut PageState) {
        let page = self.core.library().playlist(self.id, state.next.take());
        if let Some(page) = log_problem(page) {
            state.rows.extend(page.rows);
            state.next = page.next;
        }
    }

    fn all(&self) -> Vec<Arc<SiteVideo>> {
        let mut state = self.state();
        while state.next.is_some() {
            self.load(&mut state);
        }
        let videos = state.rows.iter().filter(|row| !row.gone).map(|row| {
            let video = Arc::new(row.video.clone());
            self.known.add_from_library(&video);
            video
        });
        videos.collect()
    }
}

/// A playlist that a video can be added to.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaylistChoice {
    /// For [`Watch::put`](crate::Watch::put).
    pub id: i64,
    /// What it is called.
    pub name: String,
    /// Whether the video is in it.
    pub has: bool,
}

pub fn choices(core: &curiosa_core::Core, site: &str, video: &str) -> Vec<PlaylistChoice> {
    let library = core.library();
    let chosen = log_problem(library.playlists_with(site, video)).unwrap_or_default();
    let playlists = log_problem(library.playlists()).unwrap_or_default().into_iter();
    let choices = playlists.map(|playlist| PlaylistChoice {
        id: playlist.id.0,
        has: chosen.contains(&playlist.id),
        name: playlist.name,
    });
    choices.collect()
}

/// Adds a video to a playlist, or takes it out.
pub fn put(
    core: &curiosa_core::Core,
    playlist: i64,
    video: &SiteVideo,
    put: bool,
) -> Result<(), LibraryError> {
    let playlist = PlaylistId(playlist);
    if put {
        core.library().add_to_playlist(playlist, video)
    } else {
        core.library().remove_from_playlist(playlist, &video.site, &video.item.id)
    }
}

#[cfg(test)]
mod tests {
    use crate::made_up::{self, Changes};

    #[test]
    fn a_playlist_keeps_its_order() {
        let core = made_up::core();
        let id = core.create_playlist(" For Sunday ".into()).unwrap();
        for number in 3..6 {
            let changes = Changes::default();
            let watch = core.watch("alpha".into(), format!("a-{number}"), changes.listener());
            changes.wait(|| watch.read().url);
            watch.put(id, true).unwrap();
            assert!(watch.playlists().iter().any(|choice| choice.has && choice.id == id));
        }
        let rows = core.playlists();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].name, "For Sunday");
        assert_eq!(rows[1].facts, "3 videos, 1 h 9 min");
        assert_eq!(rows[1].first.as_ref().unwrap().id, "a-3");

        let page = core.playlist(id);
        let ids = || page.videos().into_iter().map(|video| video.id).collect::<Vec<_>>();
        assert_eq!(page.read().rows.len(), 3);
        page.move_to("alpha".into(), "a-5".into(), 0).unwrap();
        assert_eq!(ids(), ["a-5", "a-3", "a-4"]);
        assert_eq!(page.read().same, 0);
        page.remove("alpha".into(), "a-3".into()).unwrap();
        let view = page.read();
        assert_eq!((view.same, view.rows.len()), (1, 1));
        assert!(view.is_own && !core.playlist(1).read().is_own);

        page.rename("For Monday".into()).unwrap();
        assert_eq!(page.read().name, "For Monday");
        page.delete().unwrap();
        assert_eq!(core.playlists().len(), 1);
    }
}
