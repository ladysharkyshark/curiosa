//! The page with short videos, one after the other.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::types::{Video, VideoPage};
use curiosa_core::{CallError, Core, FeedState, ShortDetails, Shorts, SiteVideo, What, l10n};
use iced::mouse::ScrollDelta;
use iced::widget::{button, center, column, container, mouse_area, row, space, text};
use iced::{Center, Color, Fill, Task, task};

use crate::card::{self, Names};
use crate::pictures::Pictures;
use crate::watch::{Sound, Watch};
use crate::{Element, PADDING, filters, look, niches, words};

/// How wide the names and buttons beside a short are.
const ABOUT: f32 = 310.0;
/// How much of the next one is visible.
const NEXT: f32 = 44.0;
const GAP: f32 = 12.0;
/// No short is narrower.
const NARROWEST: f32 = 180.0;

#[derive(Debug, Clone)]
pub enum Message {
    Page(u64, String, Result<VideoPage, Arc<CallError>>),
    Details(u64, Arc<SiteVideo>, Result<Arc<Video>, Arc<CallError>>),
    /// Asks a site again whose list failed.
    Retry(String),
    /// To the next one, or the one before.
    Go(bool),
    Wheel(ScrollDelta),
    /// Opens the ordinary page of the one that is visible.
    Open,
}

pub struct Page {
    id: u64,
    shorts: Shorts,
    /// The one that is visible, with its player.
    pub watch: Option<Box<Watch>>,
    /// By site. Loading stops when these are dropped.
    pages: HashMap<String, task::Handle>,
    /// The one that a site is asked for.
    loading: Option<(Arc<SiteVideo>, task::Handle)>,
    wheel: Wheel,
    /// Whether to invite someone to follow niches, because they follow none.
    invites: bool,
    /// Since when another page is above this one.
    stopped: Option<Instant>,
}

/// After this, the addresses of a video may have expired.
const OLD: Duration = Duration::from_secs(30 * 60);

impl Page {
    pub fn new(id: u64, core: &Core) -> Self {
        Self {
            id,
            shorts: Shorts::new(core),
            watch: None,
            pages: HashMap::new(),
            loading: None,
            wheel: Wheel::default(),
            invites: niches::invites(core),
            stopped: None,
        }
    }

    /// Asks the library again.
    pub fn refresh(&mut self, core: &Core) {
        self.invites = niches::invites(core);
        if let Some(watch) = &mut self.watch {
            watch.refresh(core);
        }
    }

    /// Whether every site has answered.
    pub fn is_loaded(&self) -> bool {
        !self.shorts.feed().sites().any(|(_, state)| matches!(state, FeedState::Loading))
    }

    /// Where the visible one is.
    pub fn position(&self) -> Duration {
        self.watch.as_ref().map_or(Duration::ZERO, |watch| watch.position())
    }

    /// The one that is visible.
    pub fn current(&self) -> Option<&Arc<SiteVideo>> {
        self.shorts.current()
    }

    /// Does what the message asks for. After it, call [`Self::go_on`].
    pub fn update(&mut self, message: Message, core: &Core) -> Task<crate::Message> {
        match message {
            Message::Page(id, site, result) if id == self.id => {
                match &result {
                    Ok(page) => log::info!("{site}: page with {} shorts", page.items.len()),
                    Err(error) => log::info!("{site}: {}", words::error(&site, error)),
                }
                self.pages.remove(&site);
                self.shorts.page_loaded(&site, result);
            }
            Message::Details(id, video, result) if id == self.id => {
                self.loading.take_if(|(loading, _)| Arc::ptr_eq(loading, &video));
                self.shorts.loaded(&video, result);
            }
            // Of a page that was loaded again.
            Message::Page(..) | Message::Details(..) => {}
            Message::Retry(site) => {
                if let Some(request) = self.shorts.retry_page(&site) {
                    return self.load(request, core);
                }
            }
            Message::Go(forward) => {
                self.shorts.go(forward);
            }
            Message::Wheel(delta) => {
                if let Some(forward) = self.wheel.turned(delta, Instant::now()) {
                    self.shorts.go(forward);
                }
            }
            Message::Open => {}
        }
        Task::none()
    }

    fn load(&mut self, request: curiosa_core::PageRequest, core: &Core) -> Task<crate::Message> {
        let (id, site) = (self.id, request.site.clone());
        let page = core.page(&What::Shorts, request);
        let loading = site.clone();
        let task = Task::perform(page, move |result| {
            let result = result.map_err(Arc::new);
            crate::Message::Shorts(Message::Page(id, site.clone(), result))
        });
        let (task, handle) = task.abortable();
        self.pages.insert(loading, handle.abort_on_drop());
        task
    }

    /// Loads and plays what is needed now. `watch_id` is for the player if there is a new one.
    pub fn go_on(&mut self, watch_id: u64, sound: Sound, core: &Core) -> Task<crate::Message> {
        let requests = self.shorts.pages();
        let mut tasks: Vec<_> =
            requests.into_iter().map(|request| self.load(request, core)).collect();

        let current = self.shorts.current().cloned();
        let shown = self.watch.as_ref().zip(current.as_ref());
        if !shown.is_some_and(|(watch, current)| watch.is_of(current)) {
            // The old one has to stop first.
            self.watch = None;
            self.watch = current.as_ref().map(|current| {
                let name = core.site_name(&current.site);
                Box::new(Watch::short(watch_id, name, current, core))
            });
            if let Some(watch) = &mut self.watch {
                watch.play_file(sound);
            }
            // The picture of the next one is visible below it.
            if let Some(next) = self.shorts.neighbor(true) {
                tasks.push(Task::done(crate::Message::Shown(next.clone())));
            }
        }

        // Someone who went on doesn't wait for the last one any more.
        let current = current.as_ref();
        if let Some((video, handle)) = self.loading.take_if(|(video, _)| {
            current.is_some_and(|current| !Arc::ptr_eq(current, video))
                && !matches!(
                    current.and_then(|current| self.shorts.details(current)),
                    Some(ShortDetails::Ready(_) | ShortDetails::Failed(_))
                )
        }) {
            drop(handle);
            self.shorts.canceled(&video);
        }
        if let Some(video) = self.shorts.wanted() {
            let (id, asked) = (self.id, video.clone());
            let task = Task::perform(core.short(&video), move |result| {
                let result = result.map(Arc::new).map_err(Arc::new);
                crate::Message::Shorts(Message::Details(id, asked.clone(), result))
            });
            let (task, handle) = task.abortable();
            self.loading = Some((video, handle.abort_on_drop()));
            tasks.push(task);
        }

        if let (Some(watch), Some(current)) = (&mut self.watch, current)
            && watch.is_loading()
        {
            let result = match self.shorts.details(current) {
                Some(ShortDetails::Ready(video)) => Some(Ok(video.clone())),
                Some(ShortDetails::Failed(error)) => Some(Err(error.clone())),
                Some(ShortDetails::Loading) | None => None,
            };
            if let Some(result) = result {
                tasks.push(watch.loaded(result, sound, core));
            }
        }
        Task::batch(tasks)
    }

    /// Asks for the visible one again. After it, call [`Self::go_on`].
    pub fn retry(&mut self) {
        self.shorts.retry();
        self.watch = None;
    }

    /// Stops while another page is above this one.
    pub fn stop(&mut self) {
        self.watch = None;
        self.stopped = Some(Instant::now());
    }

    /// Someone comes back, and may have hidden or marked something. After it, call [`Self::go_on`].
    pub fn resume(&mut self) {
        self.shorts.refresh();
        if self.stopped.take().is_some_and(|since| since.elapsed() > OLD) {
            self.shorts.retry();
        }
        self.watch = None;
    }

    pub fn view<'a>(
        &'a self,
        width: f32,
        height: f32,
        core: &Core,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let failed = self.shorts.feed().sites().filter_map(|(site, state)| match state {
            FeedState::Failed(error) => {
                let name = names.get(site).map_or(site, String::as_str);
                let retry = crate::Message::Shorts(Message::Retry(site.to_owned()));
                let retry = filters::link(l10n().try_again(), retry);
                Some(look::notice(&words::error(name, error), Some(retry)))
            }
            _ => None,
        });
        let failed: Vec<Element<'_>> = failed.collect();
        let Some(watch) = &self.watch else {
            let words = text(words::feed_end(core, self.shorts.feed())).center();
            let content = column![words].extend(failed).spacing(18).align_x(Center).max_width(560);
            return center(content).padding(PADDING).into();
        };

        let next = self.shorts.neighbor(true);
        let tall = (height - NEXT - GAP).max(200.0);
        let space_for_it = (width - ABOUT - 3.0 * PADDING).max(NARROWEST);
        let wide = (tall * 9.0 / 16.0).min(space_for_it).round();
        let peek: Element<'_> = match next {
            Some(next) => {
                let picture = card::picture(next.item.thumbnail.as_deref(), wide, NEXT, pictures);
                button(picture)
                    .padding(0)
                    .style(look::plain)
                    .on_press(crate::Message::Shorts(Message::Go(true)))
                    .into()
            }
            None => {
                let words = words::feed_end(core, self.shorts.feed());
                container(text(words).style(text::secondary)).center(Fill).height(NEXT).into()
            }
        };
        let player = container(watch.player(false))
            .height(tall)
            .style(|_| container::background(Color::BLACK));
        let short = column![player, peek].spacing(GAP).width(wide);
        let about = column(failed)
            .push(self.invites.then(niches::invitation))
            .push(watch.about_short())
            .spacing(18)
            .width(ABOUT);
        let about = container(about).height(tall).align_y(Center).clip(true);
        let content = row![space::horizontal(), short, about, space::horizontal()];
        mouse_area(content.spacing(PADDING))
            .on_scroll(|delta| crate::Message::Shorts(Message::Wheel(delta)))
            .into()
    }
}

/// Makes one step out of what a wheel or touchpad sends for one movement.
#[derive(Default)]
struct Wheel {
    /// How far it moved since the last step.
    moved: f32,
    stepped: Option<Instant>,
    last: Option<Instant>,
}

impl Wheel {
    /// A touchpad sends nothing for this long between two movements.
    const PAUSE: Duration = Duration::from_millis(120);
    /// A new step can follow after this, also if the touchpad never stops.
    const AGAIN: Duration = Duration::from_millis(900);
    /// The notches of a wheel can follow each other faster.
    const NOTCH: Duration = Duration::from_millis(200);
    /// In pixels.
    const FAR: f32 = 40.0;

    /// Returns whether to go forward or back, if it is time for a step.
    fn turned(&mut self, delta: ScrollDelta, now: Instant) -> Option<bool> {
        let since = |time: Option<Instant>| time.map_or(Duration::MAX, |time| now - time);
        let (y, wait) = match delta {
            ScrollDelta::Lines { y, .. } => (y * Self::FAR, Self::NOTCH),
            ScrollDelta::Pixels { y, .. } => (y, Self::AGAIN),
        };
        let paused = since(self.last) > Self::PAUSE;
        self.last = Some(now);
        if paused {
            self.moved = 0.0;
        }
        if since(self.stepped) < wait && !(paused && since(self.stepped) > Self::NOTCH) {
            return None;
        }
        self.moved += y;
        if self.moved.abs() < Self::FAR {
            return None;
        }
        let forward = self.moved < 0.0;
        (self.moved, self.stepped) = (0.0, Some(now));
        Some(forward)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(delta: ScrollDelta, every: u64, count: u64) -> Vec<bool> {
        let (mut wheel, start) = (Wheel::default(), Instant::now());
        let times = (0..count).map(|index| start + Duration::from_millis(index * every));
        times.filter_map(|now| wheel.turned(delta, now)).collect()
    }

    #[test]
    fn one_movement_is_one_step() {
        let notch = ScrollDelta::Lines { x: 0.0, y: -1.0 };
        assert_eq!(steps(notch, 300, 3), [true, true, true]);
        // One that sends several for each notch.
        assert_eq!(steps(ScrollDelta::Lines { x: 0.0, y: 1.0 }, 10, 5), [false]);
        // A swipe that takes half a second, and then goes on by itself.
        let swipe = ScrollDelta::Pixels { x: 0.0, y: -12.0 };
        assert_eq!(steps(swipe, 10, 50), [true]);
        assert_eq!(steps(ScrollDelta::Pixels { x: 0.0, y: -1.0 }, 10, 20), [false; 0]);
    }

    #[test]
    fn a_second_swipe_is_a_second_step() {
        let (mut wheel, start) = (Wheel::default(), Instant::now());
        let swipe = ScrollDelta::Pixels { x: 0.0, y: 50.0 };
        assert_eq!(wheel.turned(swipe, start), Some(false));
        assert_eq!(wheel.turned(swipe, start + Duration::from_millis(50)), None);
        assert_eq!(wheel.turned(swipe, start + Duration::from_millis(350)), Some(false));
    }
}
