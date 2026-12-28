//! The page with everything that was watched.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::{Cursor, HidingList, Watched, l10n, words};

use crate::core::{Core, Problem};
use crate::known::{Known, Rows, VideoRow};
use crate::run::{changed_rows, log_problem};

/// Everything that is new in the history since the last time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HistoryView {
    /// How many rows at the start are the same as the last time.
    pub same: u32,
    /// The rows after those.
    pub rows: Vec<HistoryRow>,
    /// Whether to call [`History::more`] when someone gets close to the end.
    pub waits: bool,
    /// Says how many are hidden, because they were made with AI.
    pub hidden: Option<String>,
}

/// A video that someone watched.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HistoryRow {
    /// Which one.
    pub video: VideoRow,
    /// Such as `Yesterday`, if it is the first one of that day.
    pub day: Option<String>,
    /// How far, from 0 to 1.
    pub part: f32,
    /// The same in words, and whether the site no longer has it.
    pub state: String,
}

/// What someone watched, the last one first.
#[derive(uniffi::Object)]
pub struct History {
    core: curiosa_core::Core,
    known: Arc<Known>,
    /// Whether it has the shorts, or the other videos.
    shorts: bool,
    state: Mutex<HistoryState>,
}

#[derive(Default)]
struct HistoryState {
    words: String,
    rows: Vec<Watched>,
    next: Option<Cursor>,
    sent: Vec<HistoryRow>,
}

#[uniffi::export]
impl Core {
    /// Reads the start of the history, without shorts.
    pub fn history(&self) -> Arc<History> {
        History::open(self, false)
    }

    /// The same for the shorts that someone watched to the end.
    pub fn shorts_history(&self) -> Arc<History> {
        History::open(self, true)
    }
}

#[uniffi::export]
impl History {
    /// Everything that is new. Only one caller can read it.
    pub fn read(&self) -> HistoryView {
        let maker = Rows::new(&self.core);
        let list = if self.shorts { HidingList::ShortsHistory } else { HidingList::History };
        let hidden = log_problem(self.core.library().hidden_in(list)).unwrap_or(0);
        let mut state = self.state();
        let mut before = None;
        let rows = state.rows.iter().map(|watched| {
            let video = Arc::new(watched.video.clone());
            self.known.add_from_library(&video);
            let day = words::day(watched.at);
            let is_new = before.as_ref() != Some(&day);
            before = Some(day.clone());
            let (part, mut state) = words::watched(&video.item, &watched.progress);
            if watched.gone {
                state = format!("{state}, {}", l10n().gone_from_site());
            }
            HistoryRow { video: maker.row(&video), day: is_new.then_some(day), part, state }
        });
        let rows = rows.collect();
        let (same, rows) = changed_rows(&mut state.sent, rows);
        let hidden = words::hidden_ai(hidden as usize);
        HistoryView { same, rows, waits: state.next.is_some(), hidden }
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

    /// Only shows videos with these words.
    pub fn search(&self, words: String) {
        let mut state = self.state();
        state.words = words;
        state.rows.clear();
        state.next = None;
        self.load(&mut state);
    }

    /// Takes a video out.
    pub fn remove(&self, site: String, id: String) -> Result<(), Problem> {
        self.core.library().forget(&site, &id)?;
        self.refresh();
        Ok(())
    }

    /// Deletes all of it.
    pub fn delete_all(&self) -> Result<(), Problem> {
        if self.shorts {
            self.core.library().clear_shorts_history()?;
        } else {
            self.core.library().clear_history()?;
        }
        self.refresh();
        Ok(())
    }
}

impl History {
    fn open(core: &Core, shorts: bool) -> Arc<Self> {
        let (core, known) = (core.core.clone(), core.known.clone());
        let history = Self { core, known, shorts, state: Mutex::default() };
        history.refresh();
        Arc::new(history)
    }

    fn state(&self) -> MutexGuard<'_, HistoryState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self, state: &mut HistoryState) {
        let (library, next) = (self.core.library(), state.next.take());
        let page = if self.shorts {
            library.shorts_history(&state.words, next)
        } else {
            library.history(&state.words, next)
        };
        if let Some(page) = log_problem(page) {
            state.rows.extend(page.rows);
            state.next = page.next;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use curiosa_core::SiteVideo;

    use crate::made_up;

    #[test]
    fn shows_what_was_watched() {
        let core = made_up::core();
        let library = core.core.library();
        for number in 0..3 {
            let video =
                SiteVideo { site: "alpha".into(), item: made_up::item("alpha", "a", number) };
            library.open_video(&video).unwrap();
            let length = Some(Duration::from_secs(60));
            library.watched_to("alpha", &video.item.id, Duration::from_secs(57), length).unwrap();
        }
        let history = core.history();
        let view = history.read();
        assert_eq!(view.rows.len(), 3);
        assert_eq!(view.rows[0].day.as_deref(), Some("Today"));
        assert_eq!(view.rows[1].day, None);
        assert_eq!((view.rows[0].part, view.rows[0].state.as_str()), (1.0, "Watched"));
        assert!(view.rows[0].video.watched);

        history.remove("alpha".into(), view.rows[1].video.id.clone()).unwrap();
        assert_eq!(history.read().rows.len(), 1, "the first one stays the same");
        history.search("nothing like that".into());
        assert_eq!((history.read().same, history.state().rows.len()), (0, 0));
        history.search(String::new());
        history.delete_all().unwrap();
        assert!(history.read().rows.is_empty());
    }
}
