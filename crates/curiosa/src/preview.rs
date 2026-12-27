//! A short video without sound, or an animated picture, on the card that the mouse is over.

use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::RequestError;
use curiosa_core::{Core, Library, SiteVideo};
use curiosa_video::{State, Video};
use iced::widget::image::Handle;
use iced::{Subscription, Task};

use crate::Message;
use crate::animation::Animation;

/// How long the mouse has to stay, so that moving over the cards loads nothing.
const WAIT: Duration = Duration::from_millis(400);
/// The key of this app's own setting in the library.
const OFF: &str = "no_previews";

pub struct Preview {
    card: Arc<SiteVideo>,
    playing: Option<Playing>,
}

enum Playing {
    Video(Box<Video>),
    /// `None` while it loads, and if that fails.
    Animation(Option<Animation>),
}

/// What moves on the card now.
pub enum Picture<'a> {
    /// And whether it has a picture already.
    Video(&'a Video, bool),
    Frame(&'a Handle),
}

/// What happens while the mouse is over a card.
#[derive(Clone, Debug)]
pub enum Event {
    Video(curiosa_video::Event),
    /// An animation is there, for this card.
    Loaded(Arc<SiteVideo>, Result<Arc<Animation>, String>),
    /// It is time for the next frame.
    Tick,
}

impl Preview {
    /// The mouse is over a card now.
    pub fn enter(card: Arc<SiteVideo>) -> (Self, Task<Message>) {
        let wait = card.clone();
        let task = Task::perform(tokio::time::sleep(WAIT), move |()| Message::Preview(wait));
        (Self { card, playing: None }, task)
    }

    /// Two cards can show the same video, so this compares the cards.
    pub fn is_of(&self, card: &Arc<SiteVideo>) -> bool {
        Arc::ptr_eq(&self.card, card)
    }

    /// Starts to load it.
    pub fn start(&mut self, core: &Core) -> Task<Event> {
        if self.playing.is_some() || !is_on(core.library()) {
            return Task::none();
        }
        let item = &self.card.item;
        if let Some(url) = &item.preview {
            self.playing = self.video(core, url).map(|video| Playing::Video(Box::new(video)));
        } else if let Some(url) = &item.animation {
            self.playing = Some(Playing::Animation(None));
            let (card, bytes) = (self.card.clone(), core.image(&self.card.site, url.clone()));
            return Task::future(async move { Event::Loaded(card, animation(bytes.await).await) });
        }
        Task::none()
    }

    fn video(&self, core: &Core, url: &str) -> Option<Video> {
        let mut builder = Video::builder(url);
        // The same as for pictures: some servers want it, and it only names the site.
        if let Some(address) = core.site(&self.card.site).and_then(|site| site.address()) {
            builder = builder.header("Referer", &format!("{address}/"));
        }
        if let Some(login) = core.media_authorization(&self.card.site, url) {
            builder = builder.header("Authorization", &login);
        }
        match builder.build() {
            Ok(video) => {
                video.set_muted(true);
                video.play();
                Some(video)
            }
            Err(error) => {
                log::warn!("{}: preview: {error}", self.card.site);
                None
            }
        }
    }

    pub fn update(&mut self, event: Event) {
        use curiosa_video::Event as Change;
        let site = &self.card.site;
        match (event, &mut self.playing) {
            (Event::Loaded(card, result), Some(Playing::Animation(animation)))
                if Arc::ptr_eq(&card, &self.card) =>
            {
                match result {
                    Ok(loaded) => {
                        log::info!("{site}: preview has {loaded}");
                        *animation = Some(loaded.start());
                    }
                    Err(error) => log::info!("{site}: preview failed: {error}"),
                }
            }
            (Event::Video(change), Some(Playing::Video(video))) => match change {
                Change::State(State::Ended) => video.play(),
                Change::State(state) => {
                    log::info!("{site}: preview is {state:?}, {:?}", video.size());
                }
                Change::Error(error) => {
                    log::info!("{site}: preview failed: {error}");
                    self.playing = None;
                }
                _ => {}
            },
            // A tick only draws the window again. The rest belongs to a card that the mouse has left.
            _ => {}
        }
    }

    pub fn picture(&self) -> Option<Picture<'_>> {
        match self.playing.as_ref()? {
            Playing::Video(video) => Some(Picture::Video(video, video.state() != State::Loading)),
            Playing::Animation(animation) => animation.as_ref().map(|a| Picture::Frame(a.frame())),
        }
    }

    pub fn subscription(&self) -> Subscription<Event> {
        match &self.playing {
            Some(Playing::Video(video)) => video.events().map(Event::Video),
            Some(Playing::Animation(Some(animation))) => {
                iced::time::every(animation.tick()).map(|_| Event::Tick)
            }
            _ => Subscription::none(),
        }
    }
}

/// Without the address in the errors, because it says what someone watches.
async fn animation(bytes: Result<Vec<u8>, RequestError>) -> Result<Arc<Animation>, String> {
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(RequestError::NotAllowed(_)) => return Err("not on the plugin's hosts".into()),
        Err(error) => return Err(format!("{error:?}")),
    };
    let decoded = tokio::task::spawn_blocking(move || Animation::decode(&bytes)).await;
    decoded.unwrap_or_else(|_| Err("the decoder crashed".into())).map(Arc::new)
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
