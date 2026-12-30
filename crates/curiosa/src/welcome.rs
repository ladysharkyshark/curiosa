//! The page of a new app: that it is for adults, and which sites it will show.

use curiosa_core::{Core, l10n, words};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Center, Fill, Theme, padding};

use crate::{Element, SCROLL, look, reach, settings};

#[derive(Debug, Clone)]
pub enum Message {
    /// Turns a site on or off.
    Site(String, bool),
    /// Someone is an adult, and wants to see the sites.
    GoOn,
    Leave,
}

pub fn view<'a>(core: &Core) -> Element<'a> {
    let message = crate::Message::Welcome;
    let off = core.library().settings().sites_off;
    let sites = words::welcome_sites(core).into_iter().map(|site| {
        let on = !off.contains(&site.id);
        let switch =
            settings::switch(on, true, move |on| message(Message::Site(site.id.clone(), on)));
        let site = settings::setting(site.name, site.has, switch);
        container(site).padding([0, 18]).style(look::panel).into()
    });
    let go_on = look::filled(l10n().welcome_go_on(), look::BOLD).style(look::primary);
    let buttons = row![
        reach::button(go_on, Some(message(Message::GoOn))),
        reach::button(look::words_button(l10n().welcome_leave()), Some(message(Message::Leave))),
    ];
    let page = column![
        look::name(56.0),
        container(look::heading(l10n().welcome_adults(), 26.0)).padding(padding::top(14)),
        text(l10n().welcome_adults_details()).style(text::secondary),
        container(look::heading(l10n().sites(), 18.0)).padding(padding::top(18)),
        column(sites).spacing(6),
        text(l10n().welcome_later()).style(text::secondary),
        container(buttons.spacing(24).align_y(Center)).padding(padding::top(18)),
    ];
    let page = container(page.spacing(8).max_width(560)).center_x(Fill).padding(24);
    // In the middle, or from the top in a low window.
    let page = scrollable(page).id(SCROLL).width(Fill).style(look::scrollbar);
    container(page)
        .center_y(Fill)
        .width(Fill)
        .style(|theme: &Theme| container::background(theme.palette().background))
        .into()
}
