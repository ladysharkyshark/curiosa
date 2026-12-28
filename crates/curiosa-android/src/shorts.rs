//! The page with short videos, one after the other.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use curiosa_core::types::{Video, VideoPage};
use curiosa_core::{
    CallError, FeedState, PageRequest, Playback, ShortDetails, Shorts, SiteVideo, What, l10n, words,
};

use crate::core::Core;
use crate::known::{Rows, VideoRow};
use crate::list::{Note, NoteAction};
use crate::niches;
use crate::run::{Listener, Stop, changed_rows, load};
use crate::watch::{ShortWatch, Watch};

/// After this, the addresses of a video may have expired.
const OLD: Duration = Duration::from_secs(30 * 60);

/// Everything that is new in the list of shorts since the last time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ShortsView {
    /// How many rows at the start are the same as the last time.
    pub same: u32,
    /// The rows after those.
    pub rows: Vec<VideoRow>,
    /// Which sites failed, and an invitation to follow niches.
    pub notes: Vec<Note>,
    /// What to say after the last one, or if there is none.
    pub end: String,
}

/// The shorts of all sites. Closing it stops everything that it still loads.
#[derive(uniffi::Object)]
pub struct ShortsList(Arc<Inner>);

struct Inner {
    core: Core,
    listener: Arc<dyn Listener>,
    state: Mutex<ShortsState>,
}

struct ShortsState {
    shorts: Shorts,
    /// By site. Loading stops when these are dropped.
    pages: HashMap<String, Stop>,
    /// The one that a site is asked for.
    loading: Option<(Arc<SiteVideo>, Stop)>,
    /// The one that is visible, with its player.
    watch: Option<(Arc<SiteVideo>, ShortWatch)>,
    /// What Kotlin has.
    sent: Vec<VideoRow>,
    stopped: Option<Instant>,
}

#[uniffi::export]
impl Core {
    /// Starts a list of shorts, and loads its first pages.
    pub fn shorts(&self, listener: Arc<dyn Listener>) -> Arc<ShortsList> {
        let state = ShortsState {
            shorts: Shorts::new(&self.core),
            pages: HashMap::new(),
            loading: None,
            watch: None,
            sent: vec![],
            stopped: None,
        };
        let list = Arc::new(Inner { core: self.share(), listener, state: Mutex::new(state) });
        list.go_on(&mut list.state());
        Arc::new(ShortsList(list))
    }
}

#[uniffi::export]
impl ShortsList {
    /// Everything that is new. Only one caller can read it.
    pub fn read(&self) -> ShortsView {
        self.0.read()
    }

    /// Goes to one of the list, and opens it for a player. What comes after it is loaded only for this one.
    pub fn show(&self, site: String, id: String, listener: Arc<dyn Listener>) -> Arc<Watch> {
        let mut state = self.0.state();
        let videos = state.shorts.feed().videos();
        let place = videos.iter().position(|video| video.site == site && video.item.id == id);
        if let Some(place) = place {
            state.shorts.go_to(place);
        }
        let current = state.shorts.current().filter(|_| place.is_some()).cloned();
        let Some(current) = current else {
            // It was hidden a moment ago, and the page will know that soon.
            drop(state);
            return self.0.core.watch_short(site, id, listener);
        };
        let playback = Playback::short(&self.0.core.core, &current);
        let watch = Watch::of_short(&self.0.core, &current, playback, listener);
        state.watch = Some((current, watch.weak()));
        self.0.go_on(&mut state);
        watch
    }

    /// Tries the list of a site again that failed.
    pub fn retry(&self, site: String) {
        let mut state = self.0.state();
        if let Some(request) = state.shorts.retry_page(&site) {
            self.0.load(&mut state, request);
        }
        drop(state);
        self.0.listener.changed();
    }

    /// Call this after someone followed a niche, because the invitation goes away then.
    pub fn refresh(&self) {
        self.0.listener.changed();
    }

    /// Asks for the visible one again. Call [`show`](Self::show) after it.
    pub fn reload(&self) {
        self.0.state().shorts.retry();
    }

    /// Call this while the page isn't visible.
    pub fn stop(&self) {
        let mut state = self.0.state();
        state.watch = None;
        state.stopped.get_or_insert_with(Instant::now);
    }

    /// Someone comes back, and may have hidden or marked something. Call [`show`](Self::show) after it.
    pub fn resume(&self) {
        let mut state = self.0.state();
        state.shorts.refresh();
        if state.stopped.take().is_some_and(|since| since.elapsed() > OLD) {
            state.shorts.retry();
        }
        self.0.go_on(&mut state);
        drop(state);
        self.0.listener.changed();
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, ShortsState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(self: &Arc<Self>, state: &mut ShortsState, request: PageRequest) {
        let site = request.site.clone();
        let core = self.core.core.clone();
        let call = async move { core.page(&What::Shorts, request).await };
        let list = Arc::downgrade(self);
        let loading = site.clone();
        let stop = load(call, move |result: Result<VideoPage, CallError>| {
            let Some(list) = list.upgrade() else { return };
            match &result {
                Ok(page) => log::info!("{site}: page with {} shorts", page.items.len()),
                Err(error) => log::info!("{site}: {}", words::error(&site, error)),
            }
            let mut state = list.state();
            state.shorts.page_loaded(&site, result.map_err(Arc::new));
            list.go_on(&mut state);
            drop(state);
            list.listener.changed();
        });
        state.pages.insert(loading, stop);
    }

    /// Loads what is needed now, and gives the visible one what is known about it. The answers wait until
    /// `state` is free again.
    fn go_on(self: &Arc<Self>, state: &mut ShortsState) {
        for request in state.shorts.pages() {
            self.load(state, request);
        }

        // Someone who went on doesn't wait for the last one any more.
        let current = state.shorts.current().cloned();
        let is_known = current.as_ref().is_some_and(|current| {
            let details = state.shorts.details(current);
            matches!(details, Some(ShortDetails::Ready(_) | ShortDetails::Failed(_)))
        });
        let is_other = |(video, _): &mut (Arc<SiteVideo>, Stop)| {
            !is_known && current.as_ref().is_some_and(|current| !Arc::ptr_eq(current, video))
        };
        if let Some((video, stop)) = state.loading.take_if(is_other) {
            drop(stop);
            state.shorts.canceled(&video);
        }

        // Nobody waits for a page that isn't visible.
        if state.stopped.is_none()
            && let Some(video) = state.shorts.wanted()
        {
            let call = self.core.core.short(&video);
            let (list, asked) = (Arc::downgrade(self), video.clone());
            let stop = load(call, move |result: Result<Video, CallError>| {
                let Some(list) = list.upgrade() else { return };
                let mut state = list.state();
                state.loading.take_if(|(video, _)| Arc::ptr_eq(video, &asked));
                state.shorts.loaded(&asked, result.map(Arc::new).map_err(Arc::new));
                list.go_on(&mut state);
                drop(state);
                list.listener.changed();
            });
            state.loading = Some((video, stop));
        }

        if let Some((video, watch)) = &state.watch {
            match state.shorts.details(video) {
                Some(ShortDetails::Ready(details)) => watch.loaded(Ok(details.clone())),
                Some(ShortDetails::Failed(error)) => watch.loaded(Err(error.clone())),
                Some(ShortDetails::Loading) | None => {}
            }
        }
    }

    fn read(&self) -> ShortsView {
        let core = &self.core.core;
        let maker = Rows::new(core);
        let mut state = self.state();
        let ShortsState { shorts, sent, .. } = &mut *state;
        let feed = shorts.feed();
        let rows = feed.videos().iter().map(|video| {
            self.core.known.add(video);
            maker.row(video)
        });
        let (same, rows) = changed_rows(sent, rows.collect());
        let notes = feed.sites().filter_map(|(site, state)| match state {
            FeedState::Failed(error) => Some(Note {
                words: words::error(&core.site_name(site), error),
                action: Some(NoteAction::Retry { site: site.into() }),
            }),
            _ => None,
        });
        let invitation = niches::invites(core).then(|| Note {
            words: l10n().follow_niches_for_shorts(),
            action: Some(NoteAction::FindNiches),
        });
        let notes = notes.chain(invitation);
        ShortsView { same, rows, notes: notes.collect(), end: words::feed_end(core, feed) }
    }
}

#[cfg(test)]
mod tests {
    use crate::made_up::{self, Changes};
    use crate::watch::State;

    #[test]
    fn plays_one_after_the_other() {
        let core = made_up::core();
        let (changes, player) = (Changes::default(), Changes::default());
        let list = core.shorts(changes.listener());
        let mut rows = vec![];
        changes.wait(|| {
            let view = list.read();
            rows.truncate(view.same as usize);
            rows.extend(view.rows);
            (rows.len() > 2).then_some(())
        });
        let watched = |place: usize| {
            let row = &rows[place];
            let watch = list.show(row.site.clone(), row.id.clone(), player.listener());
            player.wait(|| (watch.read().state == State::Ready).then_some(()));
            watch
        };
        let first = watched(0);
        assert_eq!(first.read().title, rows[0].title);
        assert_eq!(first.start().unwrap().position, 0);
        first.works();
        assert!(core.history().read().rows.is_empty());
        assert!(core.shorts_history().read().rows.is_empty(), "nobody saw its end");
        assert!(first.ended());
        assert!(!first.ended(), "only once");
        first.stop();

        let second = watched(1);
        second.start().unwrap();
        second.stop();
        let history = core.shorts_history();
        let view = history.read();
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].video.id, rows[0].id);
        assert!(core.history().read().rows.is_empty(), "it has a place of its own");

        // Its ordinary page has the rest, and stays out of the history too.
        let page = core.watch_short(rows[1].site.clone(), rows[1].id.clone(), player.listener());
        let view = player.wait(|| Some(page.read()).filter(|view| view.state == State::Ready));
        assert!(!view.related.is_empty());
        page.start().unwrap();
        page.works();
        page.at(500, Some(20_000), true);
        page.stop();
        assert!(core.history().read().rows.is_empty());
        history.delete_all().unwrap();
        assert!(core.shorts_history().read().rows.is_empty());
    }

    #[test]
    fn asks_for_nothing_while_it_is_not_visible() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.shorts(changes.listener());
        let first = changes.wait(|| list.read().rows.into_iter().next());
        list.stop();
        assert!(list.0.state().watch.is_none());
        list.resume();
        let player = Changes::default();
        let watch = list.show(first.site, first.id, player.listener());
        player.wait(|| (watch.read().state == State::Ready).then_some(()));
    }
}
