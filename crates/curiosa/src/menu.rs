//! Where one can go, at the left of every page.

use curiosa_core::l10n;
use iced::widget::{button, column, container, row, space, text};
use iced::{Center, Fill, Theme};

use crate::look::{self, Icon};
use crate::{App, Element, Message, Page, Place};

const WIDTH: f32 = 206.0;
/// With only the icons.
const SMALL: f32 = 52.0;

pub fn view(app: &App, small: bool) -> Element<'_> {
    let here = app.pages.last().and_then(Page::place);
    let item = |icon, name: String, message: Message, chosen: bool| {
        let color = if chosen {
            |theme: &Theme| theme.extended_palette().primary.base.text
        } else {
            |theme: &Theme| theme.palette().text
        };
        let name = (!small).then(|| {
            let font = if chosen { look::BOLD } else { look::FONT };
            text(name).size(17).font(font).width(Fill)
        });
        let subscriptions = matches!(message, Message::Go(Place::Subscriptions));
        let new = (subscriptions && !small && app.new > 0).then(|| {
            let style = if chosen { text::default } else { text::primary };
            text(app.new.to_string()).font(look::BOLD).style(style)
        });
        let content = row![look::icon(icon, 20.0, color)].push(name).push(new);
        button(content.spacing(12).align_y(Center).height(Fill))
            .padding([0.0, 16.0])
            .width(Fill)
            .height(look::HEIGHT)
            .style(if chosen { look::chosen } else { look::plain })
            .on_press(message)
    };
    let place = |icon, name, place| item(icon, name, Message::Go(place), here == Some(place));
    let name = (!small).then(|| container(look::name(34.0)).padding([12.0, 16.0]));

    let has_search = app.pages.last().is_some_and(Page::has_search);
    let search =
        (!has_search).then(|| item(Icon::Search, l10n().search(), Message::OpenSearch, false));
    let back = (app.pages.len() > 1).then(|| item(Icon::Back, l10n().back(), Message::Back, false));
    let incognito = app.core.library().incognito();
    let incognito = if incognito { l10n().leave_incognito() } else { l10n().go_incognito() };
    let items = column![
        name,
        place(Icon::Home, l10n().home(), Place::Home),
        place(Icon::Shorts, l10n().shorts(), Place::Shorts),
        place(Icon::Subscriptions, l10n().subscriptions(), Place::Subscriptions),
        place(Icon::Playlists, l10n().playlists(), Place::Playlists),
        place(Icon::History, l10n().history(), Place::History),
        place(Icon::Downloads, l10n().downloads(), Place::Downloads),
        search,
        back,
        space::vertical(),
        item(Icon::Incognito, incognito, Message::ToggleIncognito, false),
        place(Icon::Settings, l10n().settings(), Place::Settings),
    ];
    container(items)
        .width(if small { SMALL } else { WIDTH })
        .height(Fill)
        .padding([6.0, 0.0])
        .style(look::panel)
        .into()
}
