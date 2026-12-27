//! A short video without sound on the card that the mouse is over.

use std::sync::Arc;
use std::time::Duration;

use curiosa_core::{Core, Library, SiteVideo};
use curiosa_video::{Event, State, Video};
use iced::{Subscription, Task};

use crate::Message;

/// How long the mouse has to stay, so that moving over the cards loads nothing.
const WAIT: Duration = Duration::from_millis(400);
/// The key of this app's own setting in the library.
const OFF: &str = "no_previews";

pub struct Preview {
    card: Arc<SiteVideo>,
    video: Option<Video>,
}

impl Preview {
    /// The mouse is over a card now.
    pub fn enter(card: Arc<SiteVideo>) -> (Self, Task<Message>) {
        let wait = card.clone();
        let task = Task::perform(tokio::time::sleep(WAIT), move |()| Message::Preview(wait));
        (Self { card, video: None }, task)
    }

    /// Two cards can show the same video, so this compares the cards.
    pub fn is_of(&self, card: &Arc<SiteVideo>) -> bool {
        Arc::ptr_eq(&self.card, card)
    }

    /// Starts to load it.
    pub fn start(&mut self, core: &Core) {
        if self.video.is_some() || !is_on(core.library()) {
            return;
        }
        let Some(url) = &self.card.item.preview else { return };
        let mut builder = Video::builder(url);
        // The same as for pictures: some servers want it, and it only names the site.
        let site = core.site(&self.card.site);
        let hosts = site.iter().flat_map(|site| &site.info().site_hosts);
        if let Some(host) = hosts.into_iter().find(|host| !host.starts_with('*')) {
            builder = builder.header("Referer", &format!("https://{host}/"));
        }
        match builder.build() {
            Ok(video) => {
                video.set_muted(true);
                video.play();
                self.video = Some(video);
            }
            Err(error) => log::warn!("{}: preview: {error}", self.card.site),
        }
    }

    pub fn update(&mut self, event: Event) {
        let Some(video) = &self.video else { return };
        match event {
            Event::State(State::Ended) => video.play(),
            Event::State(state) => {
                log::info!("{}: preview is {state:?}, {:?}", self.card.site, video.size());
            }
            Event::Error(error) => {
                log::info!("{}: preview failed: {error}", self.card.site);
                self.video = None;
            }
            _ => {}
        }
    }

    /// The video, and whether it has a picture already.
    pub fn video(&self) -> Option<(&Video, bool)> {
        let video = self.video.as_ref()?;
        Some((video, video.state() != State::Loading))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let video = self.video.as_ref();
        video.map_or_else(Subscription::none, |video| video.events().map(Message::PreviewEvent))
    }
}

pub fn is_on(library: &Library) -> bool {
    !library.settings().other.contains_key(OFF)
}

pub fn set_on(settings: &mut curiosa_core::Settings, on: bool) {
    if on {
        settings.other.remove(OFF);
    } else {
        settings.other.insert(OFF.into(), "yes".into());
    }
}
