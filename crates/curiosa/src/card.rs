//! A video in a list.

use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::VideoItem;
use iced::widget::{button, column, container, image, row, sensor, space, stack, text};
use iced::{Background, Color, ContentFit, Fill, Theme, alignment, border};

use crate::pictures::Pictures;
use crate::{Element, Message, words};

const SPACING: f32 = 16.0;
/// Cards are at least this wide, if the window is.
const WIDTH: f32 = 260.0;
const TEXT_SIZE: u32 = 14;

/// A video, and the site that it is from.
#[derive(Debug)]
pub struct Card {
    pub site: String,
    pub site_name: String,
    pub item: VideoItem,
}

/// Shows cards in as many columns as fit.
pub fn grid<'a>(cards: &'a [Arc<Card>], width: f32, pictures: &'a Pictures) -> Element<'a> {
    let columns = ((width + SPACING) / (WIDTH + SPACING)).floor().max(1.0);
    let card_width = (width - (columns - 1.0) * SPACING) / columns;
    let rows = cards.chunks(columns as usize).map(|cards| {
        row(cards.iter().map(|card| view(card, card_width, pictures))).spacing(SPACING).into()
    });
    column(rows).spacing(SPACING).into()
}

fn view<'a>(card: &'a Arc<Card>, width: f32, pictures: &'a Pictures) -> Element<'a> {
    let item = &card.item;
    let height = width * 9.0 / 16.0;
    let url = item.thumbnail.as_deref();
    let picture: Element<'_> = match url.and_then(|url| pictures.get(url)) {
        Some(handle) => {
            image(handle).content_fit(ContentFit::Cover).width(width).height(height).into()
        }
        None => space().into(),
    };
    let picture = container(picture).width(width).height(height).style(|theme: &Theme| {
        container::background(theme.extended_palette().background.weak.color)
    });

    let quality = item.height.map(|height| format!("{height}p"));
    let duration =
        item.duration.map(|seconds| words::time(Duration::from_secs(u64::from(seconds))));
    let badges = [quality, duration].into_iter().flatten().map(badge);
    let badges = container(row(badges).spacing(4))
        .padding(6)
        .width(Fill)
        .height(Fill)
        .align_x(alignment::Horizontal::Right)
        .align_y(alignment::Vertical::Bottom);

    // Two lines for every title, so that the rows line up.
    let title = text(&item.title).size(TEXT_SIZE).height(TEXT_SIZE * 13 / 10 * 2 + 1);
    let facts = text(words::facts(&card.site_name, item))
        .size(12)
        .wrapping(text::Wrapping::None)
        .style(text::secondary);
    let content = column![
        stack![picture, badges].width(width).height(height),
        title,
        container(facts).width(width).clip(true),
    ];
    let card_view = button(content.spacing(4).width(width))
        .padding(0)
        .on_press_with(|| Message::Open(card.clone()))
        .style(plain);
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

fn badge<'a>(words: String) -> Element<'a> {
    let style = |_: &Theme| container::Style {
        text_color: Some(Color::WHITE),
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.75))),
        border: border::rounded(3),
        ..Default::default()
    };
    container(text(words).size(12)).padding([1, 5]).style(style).into()
}

/// Looks like its content, with a hint while the mouse is over it.
fn plain(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.extended_palette();
    let text_color = match status {
        button::Status::Hovered | button::Status::Pressed => palette.primary.strong.color,
        _ => palette.background.base.text,
    };
    button::Style { text_color, ..Default::default() }
}
