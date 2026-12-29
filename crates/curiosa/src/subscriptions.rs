//! The page with new videos of the creators that someone follows.

use std::sync::Arc;

use curiosa_core::{Core, Cursor, HidingList, Library, SiteNiche, SiteVideo, Subscription, l10n};
use iced::widget::{button, column, container, row, sensor, space, text};
use iced::{Center, Fill, padding};

use crate::card::{self, Names};
use crate::pictures::Pictures;
use crate::{Element, filters, list, look, niches, watch};

const CREATORS: f32 = 236.0;
/// Narrower pages have the creators below the videos.
const TWO_COLUMNS: f32 = 760.0;

#[derive(Debug, Clone)]
pub enum Message {
    More,
    MarkSeen,
}

#[derive(Default)]
pub struct Subscriptions {
    pub scroll: f32,
    creators: Vec<Subscription>,
    niches: Vec<SiteNiche>,
    /// Whether some site has niches to follow.
    has_niches: bool,
    new: Vec<Arc<SiteVideo>>,
    seen: Vec<Arc<SiteVideo>>,
    next: Option<Cursor>,
    /// How many videos are hidden, because they were made with AI.
    hidden: u32,
}

impl Subscriptions {
    /// Reads everything again, at least as many videos as there were.
    pub fn refresh(&mut self, core: &Core) {
        let library = core.library();
        self.niches = watch::log_problem(library.followed_niches()).unwrap_or_default();
        self.has_niches = !core.sites_with_niches().is_empty();
        self.creators = watch::log_problem(core.followed_creators()).unwrap_or_default();
        let count = self.count();
        self.new.clear();
        self.seen.clear();
        self.next = None;
        self.hidden = watch::log_problem(library.hidden_in(HidingList::NewVideos)).unwrap_or(0);
        self.load(library);
        while self.count() < count && self.next.is_some() {
            self.load(library);
        }
    }

    fn count(&self) -> usize {
        self.new.len() + self.seen.len()
    }

    fn load(&mut self, library: &Library) {
        let page = library.new_videos(None, self.next.take());
        if let Some(page) = watch::log_problem(page) {
            for row in page.rows.into_iter().filter(|row| !row.gone) {
                let list = if row.new { &mut self.new } else { &mut self.seen };
                list.push(Arc::new(row.video));
            }
            self.next = page.next;
        }
    }

    pub fn update(&mut self, message: Message, core: &Core) {
        let library = core.library();
        match message {
            Message::More if self.next.is_some() => self.load(library),
            Message::More => {}
            Message::MarkSeen => {
                watch::log_problem(library.mark_all_seen(None));
                self.refresh(core);
            }
        }
    }

    pub fn view<'a>(&'a self, width: f32, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        let title = container(look::heading(l10n().subscriptions(), 30.0)).center_y(look::HEIGHT);
        if self.creators.is_empty() {
            return column![title, text(l10n().no_subscriptions()).style(text::secondary)]
                .push(self.niches(names, pictures))
                .spacing(16)
                .padding(padding::vertical(18))
                .into();
        }
        // Of all of them, not only the ones that are in the list so far.
        let count: u32 = self.creators.iter().map(|creator| creator.new).sum();
        let mark = look::filled(l10n().mark_all_seen(), look::MEDIUM)
            .style(look::secondary)
            .on_press_maybe(
                (count > 0).then_some(crate::Message::Subscriptions(Message::MarkSeen)),
            );
        let head = row![title.width(Fill), mark].align_y(Center);

        let two_columns = width >= TWO_COLUMNS;
        let videos_width = if two_columns { width - CREATORS - 28.0 } else { width };
        let title = if count == 0 { l10n().nothing_new() } else { l10n().new_videos(count) };
        let grid = |videos| card::grid(videos, videos_width, names, pictures);
        let seen = (!self.seen.is_empty()).then(|| look::heading(l10n().seen(), 22.0));
        let more = self.next.is_some().then(|| {
            sensor(space().height(1))
                .key(self.count())
                .anticipate(1000)
                .on_show(|_| crate::Message::Subscriptions(Message::More))
        });
        let new = (!self.new.is_empty()).then(|| grid(&self.new));
        let videos = column![
            look::heading(title, 22.0),
            look::hidden_ai(self.hidden),
            new,
            seen,
            grid(&self.seen),
            more
        ];
        let videos = videos.spacing(14).width(videos_width);

        let title = l10n().creators(self.creators.len());
        let creators = self.creators.iter().map(|subscription| {
            let creator = &subscription.creator;
            let avatar = creator.item.avatar.as_deref();
            let picture = card::picture(avatar, 40.0, 40.0, pictures);
            let picture: Element<'_> = match &creator.item.avatar {
                Some(url) => sensor(picture)
                    .key_ref(url.as_str())
                    .on_show(|_| crate::Message::Avatar(creator.site.clone(), url.clone()))
                    .into(),
                None => picture,
            };
            let name = text(&creator.item.name).font(look::BOLD).line_height(1.2);
            let site = text(list::name(names, &creator.site)).style(text::secondary);
            let new = (subscription.new > 0)
                .then(|| text(subscription.new.to_string()).font(look::BOLD).style(text::primary));
            let content = row![picture, column![name, site].width(Fill), new];
            let (id, name) = (creator.item.id.clone(), creator.item.name.clone());
            button(content.spacing(12).align_y(Center))
                .padding([6, 0])
                .width(Fill)
                .style(look::plain)
                .on_press(crate::Message::Creator(creator.site.clone(), id, name))
                .into()
        });
        let help = text(l10n().subscriptions_are_local());
        let creators = column![look::heading(title, 22.0), column(creators)]
            .push(help.style(text::secondary))
            .spacing(10);
        let creators = column![creators, self.niches(names, pictures)].spacing(28);
        let content: Element<'_> = if two_columns {
            row![videos, creators.width(CREATORS)].spacing(28).into()
        } else {
            column![videos, creators].spacing(28).into()
        };
        column![head, content].spacing(16).padding(padding::vertical(18)).into()
    }

    /// The niches that someone follows, and where to find more.
    fn niches<'a>(&'a self, names: &'a Names, pictures: &'a Pictures) -> Option<Element<'a>> {
        if self.niches.is_empty() && !self.has_niches {
            return None;
        }
        let title = if self.niches.is_empty() {
            l10n().niches()
        } else {
            l10n().niche_count(self.niches.len())
        };
        let rows = self.niches.iter().map(|niche| niches::line(niche, names, pictures));
        let none = self.niches.is_empty().then(|| text(l10n().no_niches_followed()));
        let find = filters::link(l10n().find_niches(), crate::Message::FindNiches);
        let niches = column![look::heading(title, 22.0), column(rows)]
            .push(none.map(|words| words.style(text::secondary)))
            .push(self.has_niches.then_some(find));
        Some(niches.spacing(10).into())
    }
}
