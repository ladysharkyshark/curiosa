//! A video in a list.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::SiteVideo;
use iced::widget::{button, column, container, image, row, sensor, space, stack, text};
use iced::{ContentFit, Fill, Theme, padding};

use crate::pictures::Pictures;
use crate::{Element, Message, look, words};

const SPACING: f32 = 20.0;
/// Cards are at least this wide, if the window is.
const WIDTH: f32 = 260.0;
const TITLE: f32 = 17.0;
const LINE: f32 = 1.2;

/// The names of the sites, by ID.
pub type Names = HashMap<String, String>;

/// Shows cards in as many columns as fit.
pub fn grid<'a>(
    cards: &'a [Arc<SiteVideo>],
    width: f32,
    names: &'a Names,
    pictures: &'a Pictures,
) -> Element<'a> {
    let columns = ((width + SPACING) / (WIDTH + SPACING)).floor().max(1.0);
    let card_width = (width - (columns - 1.0) * SPACING) / columns;
    let rows = cards.chunks(columns as usize).map(|cards| {
        row(cards.iter().map(|card| view(card, card_width, names, pictures)))
            .spacing(SPACING)
            .into()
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
    let url = item.thumbnail.as_deref();
    let picture: Element<'_> = match url.and_then(|url| pictures.get(url)) {
        Some(handle) => {
            image(handle).content_fit(ContentFit::Cover).width(width).height(height).into()
        }
        None => space().into(),
    };
    let picture = container(picture).width(width).height(height).style(look::panel);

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
    let picture = stack![picture].push(duration).width(width).height(height);
    let content = column![picture, title, facts];
    let card_view = button(content.spacing(6).width(width))
        .padding(0)
        .on_press_with(|| Message::Open(card.clone()))
        .style(look::plain);
    match url {
        Some(url) => sensor(card_view)
            .key_ref(url)
            .anticipate(400)
            .on_show(|_| Message::Shown(card.clone()))
            // Without this, it is not reported when it becomes visible again.
            .on_hide(Message::Hidden)
            .into(),
        None => card_view.into(),
    }
}
