//! A video in a list.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::{Progress, SiteVideo};
use iced::widget::{button, column, container, image, mouse_area, row, sensor, space, stack, text};
use iced::{Center, ContentFit, Fill, Theme, padding};

use crate::look::Icon;
use crate::pictures::Pictures;
use crate::preview::{Picture, Preview};
use crate::{Element, Message, look, words};

const SPACING: f32 = 20.0;
/// Cards are at least this wide, if the window is.
const WIDTH: f32 = 260.0;
const TITLE: f32 = 17.0;
const LINE: f32 = 1.2;

/// The names of the sites, by ID.
pub type Names = HashMap<String, String>;

/// Shows cards in as many columns as fit. `more` is below each of them.
pub fn grid<'a>(
    cards: &'a [Arc<SiteVideo>],
    width: f32,
    names: &'a Names,
    pictures: &'a Pictures,
    more: impl Fn(&'a Arc<SiteVideo>) -> Option<Element<'a>>,
) -> Element<'a> {
    let columns = ((width + SPACING) / (WIDTH + SPACING)).floor().max(1.0);
    let card_width = (width - (columns - 1.0) * SPACING) / columns;
    let rows = cards.chunks(columns as usize).map(|cards| {
        let cards = cards.iter().map(|card| {
            let card_view = view(card, card_width, names, pictures);
            match more(card) {
                Some(more) => column![card_view, more].spacing(4).width(card_width).into(),
                None => card_view,
            }
        });
        row(cards).spacing(SPACING).into()
    });
    column(rows).spacing(SPACING).into()
}

fn view<'a>(
    card: &'a Arc<SiteVideo>,
    width: f32,
    names: &'a Names,
    pictures: &'a Pictures,
) -> Element<'a> {
    let item = &card.item;
    let height = width * 9.0 / 16.0;
    let picture = picture(item.thumbnail.as_deref(), width, height, pictures);

    let duration = item.duration.map(|seconds| {
        let words = words::time(Duration::from_secs(u64::from(seconds)));
        // A notch in the corner of the picture.
        let notch = container(text(words).size(15).font(look::BOLD))
            .padding(padding::top(3).left(8))
            .style(|theme: &Theme| container::background(theme.palette().background));
        container(notch).width(Fill).height(Fill).align_right(Fill).align_bottom(Fill)
    });

    let line = |words, size| text(words).size(size).wrapping(text::Wrapping::None);
    // Two lines for every title, so that the rows line up.
    let title =
        text(&item.title).size(TITLE).font(look::BOLD).line_height(LINE).height(TITLE * LINE * 2.0);
    let creator = item.creator.as_ref().map_or("", |creator| &creator.name);
    let site = names.get(&card.site).unwrap_or(&card.site);
    let facts = row![
        container(line(creator, 15.0).style(text::secondary)).width(Fill).clip(true),
        line(site, 15.0).style(text::secondary),
    ]
    .spacing(8);
    let preview = pictures.preview.as_ref().filter(|preview| preview.is_of(card));
    let picture = match preview.and_then(Preview::picture) {
        // The picture stays on top until there is another one.
        Some(Picture::Video(video, plays)) => {
            stack![curiosa_video::video(video)].push((!plays).then_some(picture))
        }
        Some(Picture::Frame(frame)) => {
            stack![image(frame).content_fit(ContentFit::Cover).width(width).height(height)]
        }
        None => stack![picture],
    };
    let picture = picture.push(duration).push(check(card, pictures)).width(width).height(height);
    let content = column![picture, title, facts];
    let card_view = button(content.spacing(6).width(width))
        .padding(0)
        .on_press_with(|| Message::Open(card.clone()))
        .style(look::plain);
    if item.preview.is_none() && item.animation.is_none() {
        return seen(card, card_view);
    }
    let card_view = mouse_area(card_view)
        .on_enter(Message::Enter(card.clone()))
        .on_exit(Message::Leave(card.clone()));
    seen(card, card_view)
}

/// Tells that someone has watched this video, in the top right corner of its picture.
fn check<'a>(card: &SiteVideo, pictures: &Pictures) -> Option<Element<'a>> {
    let icon = || look::icon(Icon::Check, 20.0, |theme| theme.palette().primary);
    // On this computer, or somewhere else with the account of the site.
    let on_site = card.item.watched.is_some_and(|watched| watched.finished);
    (on_site || pictures.seen.has(card)).then(|| {
        // A notch, like the length.
        let notch = container(icon())
            .padding(padding::bottom(4).left(4))
            .style(|theme: &Theme| container::background(theme.palette().background));
        container(notch).width(Fill).height(Fill).align_right(Fill).align_top(Fill).into()
    })
}

/// The picture of a video in a list, with its check mark.
fn small<'a>(card: &SiteVideo, (width, height): (f32, f32), pictures: &'a Pictures) -> Element<'a> {
    let picture = picture(card.item.thumbnail.as_deref(), width, height, pictures);
    stack![picture].push(check(card, pictures)).width(width).height(height).into()
}

/// A picture, or an area where it will be.
pub fn picture<'a>(
    url: Option<&str>,
    width: f32,
    height: f32,
    pictures: &'a Pictures,
) -> Element<'a> {
    let picture: Element<'_> = match url.and_then(|url| pictures.get(url)) {
        Some(handle) => {
            image(handle).content_fit(ContentFit::Cover).width(width).height(height).into()
        }
        None => space().into(),
    };
    container(picture).width(width).height(height).style(look::panel).into()
}

/// Loads the picture of a video when this becomes visible.
pub fn seen<'a>(card: &'a Arc<SiteVideo>, view: impl Into<Element<'a>>) -> Element<'a> {
    match &card.item.thumbnail {
        Some(url) => sensor(view)
            .key_ref(url.as_str())
            .anticipate(400)
            .on_show(|_| Message::Shown(card.clone()))
            // Without this, it is not reported when it becomes visible again.
            .on_hide(Message::Hidden)
            .into(),
        None => view.into(),
    }
}

/// A video that someone can carry on with, which is as wide as it can be.
pub fn unfinished<'a>(
    card: &'a Arc<SiteVideo>,
    progress: Progress,
    pictures: &'a Pictures,
) -> Element<'a> {
    let item = &card.item;
    let line = |words: &'a str| text(words).wrapping(text::Wrapping::None);
    let title =
        container(line(&item.title).size(TITLE).font(look::BOLD).line_height(LINE)).clip(true);
    let creator = item.creator.as_ref().map_or("", |creator| &creator.name);
    let length = item.duration.map(|seconds| Duration::from_secs(u64::from(seconds)));
    let left = length.map(|length| {
        text(format!("{} left", words::length(length.saturating_sub(progress.position))))
    });
    let bar = length.map(|length| {
        look::progress(progress.position.as_secs_f32() / length.as_secs_f32().max(1.0))
    });
    let about = column![title, line(creator).style(text::secondary), space::vertical(), left, bar];
    let content = row![
        small(card, (190.0, 107.0), pictures),
        about.width(Fill).height(107).padding([10, 14]),
    ];
    let view = button(content)
        .padding(0)
        .width(Fill)
        .on_press_with(|| Message::Open(card.clone()))
        .style(look::secondary);
    seen(card, view)
}

/// A video with its picture at the left, for lists. `more` is below the names.
pub fn line<'a>(
    card: &'a Arc<SiteVideo>,
    gone: bool,
    more: Option<Element<'a>>,
    names: &'a Names,
    pictures: &'a Pictures,
) -> Element<'a> {
    let item = &card.item;
    let site = names.get(&card.site).unwrap_or(&card.site);
    let creator = item.creator.as_ref().map(|creator| creator.name.as_str());
    let gone = gone.then_some("no longer on the site");
    let facts = creator.into_iter().chain([site.as_str()]).chain(gone);
    let facts = text(facts.collect::<Vec<_>>().join(", ")).style(text::secondary);
    let title = text(&item.title).size(TITLE).font(look::BOLD).line_height(LINE);
    let title = container(title.wrapping(text::Wrapping::None)).clip(true);
    let about = column![title, facts, more].width(Fill);
    let picture = small(card, (142.0, 80.0), pictures);
    let view = button(row![picture, about].spacing(16).align_y(Center))
        .padding(0)
        .width(Fill)
        .on_press_with(|| Message::Open(card.clone()))
        .style(look::plain);
    seen(card, view)
}
