//! The page with the playlists, and the videos of one of them.

use std::sync::Arc;
use std::time::Duration;

use curiosa_core::{
    Cursor, HidingList, Library, Playlist, PlaylistId, PlaylistVideo, SiteVideo, l10n,
};
use iced::widget::{button, column, container, mouse_area, row, sensor, space, text, text_input};
use iced::{Center, Fill, Theme, mouse, padding};

use crate::card::{self, Names};
use crate::look::{self, Icon};
use crate::pictures::Pictures;
use crate::{Element, watch, words};

/// Narrower pages have the videos below the playlists.
const TWO_COLUMNS: f32 = 760.0;

#[derive(Debug, Clone)]
pub enum Message {
    Choose(PlaylistId),
    More,
    /// The site and ID of a video.
    Remove(String, String),
    /// Takes the video at this place.
    Drag(usize),
    /// Moves it here.
    Over(usize),
    Drop,
    /// Starts to name a new playlist, or the one that is open.
    Name(Naming),
    Typed(String),
    Save,
    Cancel,
    Ask,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    New,
    Rename,
}

pub struct Playlists {
    pub scroll: f32,
    all: Vec<Playlist>,
    firsts: Vec<Option<Arc<SiteVideo>>>,
    chosen: PlaylistId,
    rows: Vec<(Arc<SiteVideo>, bool)>,
    next: Option<Cursor>,
    /// How many videos are hidden, because they were made with AI.
    hidden: u32,
    /// Where the video that is dragged was, and where it is now.
    dragged: Option<(usize, usize)>,
    naming: Option<(Naming, String)>,
    asking: bool,
}

impl Playlists {
    pub fn new(library: &Library) -> Self {
        let mut playlists = Self {
            scroll: 0.0,
            all: vec![],
            firsts: vec![],
            chosen: PlaylistId::WATCH_LATER,
            rows: vec![],
            next: None,
            hidden: 0,
            dragged: None,
            naming: None,
            asking: false,
        };
        playlists.refresh(library);
        playlists
    }

    /// Reads everything again, at least as many videos as there were.
    pub fn refresh(&mut self, library: &Library) {
        self.all = watch::log_problem(library.playlists()).unwrap_or_default();
        self.firsts =
            self.all.iter_mut().map(|playlist| playlist.first.take().map(Arc::new)).collect();
        if !self.all.iter().any(|playlist| playlist.id == self.chosen) {
            self.chosen = PlaylistId::WATCH_LATER;
        }
        self.dragged = None;
        let count = self.rows.len();
        self.rows.clear();
        self.next = None;
        self.hidden =
            watch::log_problem(library.hidden_in(HidingList::Playlist(self.chosen))).unwrap_or(0);
        self.load(library);
        while self.rows.len() < count && self.next.is_some() {
            self.load(library);
        }
    }

    fn load(&mut self, library: &Library) {
        let page = library.playlist(self.chosen, self.next.take());
        if let Some(page) = watch::log_problem(page) {
            let rows = page.rows.into_iter();
            self.rows.extend(rows.map(|PlaylistVideo { video, gone }| (Arc::new(video), gone)));
            self.next = page.next;
        }
    }

    pub fn dragging(&self) -> bool {
        self.dragged.is_some()
    }

    /// Everything that the site still has.
    pub fn videos(&mut self, library: &Library) -> Vec<Arc<SiteVideo>> {
        while self.next.is_some() {
            self.load(library);
        }
        self.rows.iter().filter(|(_, gone)| !gone).map(|(video, _)| video.clone()).collect()
    }

    pub fn update(&mut self, message: Message, library: &Library) {
        match message {
            Message::Choose(playlist) => {
                self.chosen = playlist;
                self.rows.clear();
                self.naming = None;
                self.asking = false;
                self.refresh(library);
            }
            Message::More if self.next.is_some() => self.load(library),
            Message::More => {}
            Message::Remove(site, id) => {
                watch::log_problem(library.remove_from_playlist(self.chosen, &site, &id));
                self.refresh(library);
            }
            Message::Drag(place) => self.dragged = Some((place, place)),
            Message::Over(place) => {
                if let Some((_, now)) = &mut self.dragged
                    && place < self.rows.len()
                {
                    let video = self.rows.remove(*now);
                    self.rows.insert(place, video);
                    *now = place;
                }
            }
            Message::Drop => {
                if let Some((from, to)) = self.dragged.take()
                    && from != to
                {
                    let (video, _) = &self.rows[to];
                    let (site, id) = (&video.site, &video.item.id);
                    watch::log_problem(library.move_in_playlist(self.chosen, site, id, to));
                    self.refresh(library);
                }
            }
            Message::Name(naming) => {
                let name = self.all.iter().find(|playlist| playlist.id == self.chosen);
                let name = name.filter(|_| naming == Naming::Rename);
                let name = name.map_or_else(String::new, |playlist| playlist.name.clone());
                self.naming = Some((naming, name));
            }
            Message::Typed(words) => {
                if let Some((_, name)) = &mut self.naming {
                    *name = words;
                }
            }
            Message::Save => {
                let Some((naming, name)) = self.naming.take() else { return };
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                match naming {
                    Naming::New => {
                        if let Some(id) = watch::log_problem(library.create_playlist(name)) {
                            self.chosen = id;
                            self.rows.clear();
                        }
                    }
                    Naming::Rename => {
                        watch::log_problem(library.rename_playlist(self.chosen, name));
                    }
                }
                self.refresh(library);
            }
            Message::Cancel => {
                self.naming = None;
                self.asking = false;
            }
            Message::Ask => self.asking = true,
            Message::Delete => {
                self.asking = false;
                watch::log_problem(library.delete_playlist(self.chosen));
                self.rows.clear();
                self.refresh(library);
            }
        }
    }

    /// `keeps` says whether the library takes anything new, and `favourites` whether a site has some.
    pub fn view<'a>(
        &'a self,
        width: f32,
        keeps: bool,
        favourites: bool,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let message = crate::Message::Playlists;
        let new = look::filled(l10n().new_playlist(), look::BOLD)
            .style(look::primary)
            .on_press_maybe(keeps.then_some(message(Message::Name(Naming::New))));
        let head = row![container(look::heading(l10n().playlists(), 30.0)).width(Fill), new];
        let naming = self.naming.as_ref().map(|(naming, name)| {
            let field = text_input(&l10n().playlist_name(), name)
                .id(NAME)
                .on_input(move |name| message(Message::Typed(name)))
                .on_submit(message(Message::Save))
                .size(17)
                .padding([0, 14])
                .style(look::field);
            let new = *naming == Naming::New;
            let save = if new { l10n().create() } else { l10n().rename() };
            let save = look::filled(save, look::BOLD)
                .style(look::primary)
                .on_press_maybe((!name.trim().is_empty()).then_some(message(Message::Save)));
            let cancel = look::words_button(l10n().cancel()).on_press(message(Message::Cancel));
            let content = row![field, cancel, save].spacing(16).align_y(Center);
            container(content).style(look::panel)
        });

        let two_columns = width >= TWO_COLUMNS;
        let cards = self.all.iter().zip(&self.firsts).map(|(playlist, first)| {
            let chosen = playlist.id == self.chosen;
            let picture = card::picture(
                first.as_ref().and_then(|first| first.item.thumbnail.as_deref()),
                96.0,
                54.0,
                pictures,
            );
            let mut facts = l10n().playlist_videos(playlist.videos);
            if !playlist.length.is_zero() {
                facts = format!("{facts}, {}", words::length(playlist.length));
            }
            let about = column![
                container(
                    text(&playlist.name).size(17).font(look::BOLD).wrapping(text::Wrapping::None)
                )
                .clip(true),
                text(facts),
            ];
            let content = row![picture, about.width(Fill)].spacing(12).align_y(Center);
            let view = button(content)
                .padding(padding::all(6).right(12))
                .width(if two_columns { Fill } else { 300.into() })
                .style(if chosen { look::chosen } else { look::secondary })
                .on_press(message(Message::Choose(playlist.id)));
            match first {
                Some(first) => card::seen(first, view),
                None => view.into(),
            }
        });
        // They are on the sites.
        let favourites = favourites.then(|| {
            let about = column![
                text(l10n().favorites()).size(17).font(look::BOLD),
                text(l10n().favorites_from()),
            ];
            let about = container(about).height(54).align_y(Center);
            button(about)
                .padding([6, 12])
                .width(if two_columns { Fill } else { 300.into() })
                .style(look::secondary)
                .on_press(crate::Message::Favourites)
                .into()
        });
        let cards = cards.chain(favourites);
        let videos = self.videos_view(keeps, names, pictures);
        let content: Element<'_> = if two_columns {
            row![column(cards).spacing(6).width(300), videos].spacing(28).into()
        } else {
            column![row(cards).spacing(6).wrap(), videos].spacing(20).into()
        };
        column![head.align_y(Center), naming, content]
            .spacing(16)
            .padding(padding::vertical(18))
            .into()
    }

    fn videos_view<'a>(
        &'a self,
        keeps: bool,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let message = crate::Message::Playlists;
        let any = self.rows.iter().any(|(_, gone)| !gone);
        let play = button(
            row![
                look::icon(Icon::Play, 18.0, |theme| theme.extended_palette().primary.base.text),
                text(l10n().play_all()).font(look::BOLD),
            ]
            .spacing(8)
            .align_y(Center)
            .height(Fill),
        );
        let play = play
            .height(look::HEIGHT)
            .padding([0, 16])
            .style(look::primary)
            .on_press_maybe(any.then_some(crate::Message::PlayAll { shuffled: false }));
        let shuffle = look::words_button(l10n().shuffle())
            .on_press_maybe(any.then_some(crate::Message::PlayAll { shuffled: true }));
        let download = look::words_button(l10n().download_all())
            .on_press_maybe((any && keeps).then_some(crate::Message::DownloadAll));
        // "Watch later" always stays.
        let own = self.chosen != PlaylistId::WATCH_LATER;
        let rename = own.then(|| {
            look::words_button(l10n().rename()).on_press(message(Message::Name(Naming::Rename)))
        });
        let delete =
            own.then(|| look::words_button(l10n().delete_ask()).on_press(message(Message::Ask)));
        let actions = row![play, shuffle, download, space::horizontal(), rename, delete];
        let asking = self.asking.then(|| {
            look::question(
                &l10n().delete_playlist_question(),
                l10n().delete_playlist(),
                message(Message::Delete),
                message(Message::Cancel),
            )
        });
        let rows = self.rows.iter().enumerate().map(|(place, (card, gone))| {
            let item = &card.item;
            let handle = look::icon(Icon::DragIndicator, 20.0, |theme| {
                theme.extended_palette().secondary.base.color
            });
            let handle = mouse_area(container(handle).center_y(80).padding([0, 6]))
                .on_press(message(Message::Drag(place)))
                .interaction(mouse::Interaction::Grab);
            let time = item
                .duration
                .map(|seconds| text(words::time(Duration::from_secs(u64::from(seconds)))));
            let remove = Message::Remove(card.site.clone(), item.id.clone());
            let remove = look::words_button(l10n().remove()).on_press(message(remove));
            let video = card::line(card, *gone, None, crate::Message::Open, names, pictures);
            let content = row![handle, video, time, remove].spacing(16).align_y(Center).width(Fill);
            let dragged = self.dragged.is_some_and(|(_, now)| now == place);
            let content = container(content).padding([7, 0]).style(move |theme: &Theme| {
                if dragged { look::panel(theme) } else { container::Style::default() }
            });
            mouse_area(content).on_enter(message(Message::Over(place))).into()
        });
        let more = self.next.is_some().then(|| {
            sensor(space().height(1))
                .key(self.rows.len())
                .anticipate(1000)
                .on_show(move |_| message(Message::More))
        });
        let help = match self.rows.len() {
            0 if self.hidden > 0 => String::new(),
            0 => l10n().playlist_empty(),
            1 => String::new(),
            _ => l10n().playlist_drag(),
        };
        column![actions.spacing(14).align_y(Center), asking]
            .push(look::hidden_ai(self.hidden))
            .push(column(rows))
            .push(more)
            .push(text(help).style(text::secondary))
            .spacing(8)
            .width(Fill)
            .into()
    }
}

/// The field for a playlist's name.
pub const NAME: &str = "playlist";

#[cfg(test)]
mod tests {
    use curiosa_core::types::VideoItem;

    use super::*;

    #[test]
    fn dragged_videos_stay_where_they_were_dropped() {
        let library = Library::in_memory().unwrap();
        for id in ["a", "b", "c"] {
            let item = VideoItem {
                id: id.into(),
                title: id.into(),
                thumbnail: None,
                preview: None,
                animation: None,
                watched: None,
                duration: None,
                height: None,
                views: None,
                rating: None,
                uploaded: None,
                creator: None,
                ai: false,
            };
            let video = SiteVideo { site: "site".into(), item };
            library.add_to_playlist(PlaylistId::WATCH_LATER, &video).unwrap();
        }
        let mut page = Playlists::new(&library);
        let order = |page: &Playlists| {
            page.rows.iter().map(|(video, _)| video.item.id.as_str()).collect::<String>()
        };
        assert_eq!(order(&page), "abc");
        for message in [Message::Drag(2), Message::Over(1), Message::Over(0), Message::Drop] {
            page.update(message, &library);
        }
        assert_eq!(order(&page), "cab");
        assert_eq!(order(&Playlists::new(&library)), "cab");
        // Without a video, the mouse only passes.
        page.update(Message::Over(1), &library);
        assert_eq!(order(&page), "cab");
    }
}
