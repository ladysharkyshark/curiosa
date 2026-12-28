//! Colours, fonts, icons and the shapes of small things.

use curiosa_core::l10n;
use iced::overlay::menu;
use iced::theme::Palette;
use iced::theme::palette::{Extended, Pair};
use iced::widget::{
    Svg, button, column, container, pick_list, row, scrollable, slider, space, svg, text,
    text_input,
};
use iced::{Border, Center, Color, Fill, Font, Shadow, Theme, border, color, font};

use crate::{Element, Message};

pub type Button<'a> = button::Button<'a, Message, Theme, curiosa_video::Renderer>;

/// Every font that the app needs, so that it looks the same everywhere.
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../fonts/AlegreyaSans-Regular.ttf"),
    include_bytes!("../fonts/AlegreyaSans-Medium.ttf"),
    include_bytes!("../fonts/AlegreyaSans-Bold.ttf"),
    include_bytes!("../fonts/Alegreya-BoldItalic.ttf"),
];
pub const FONT: Font = Font::with_name("Alegreya Sans");
pub const MEDIUM: Font = Font { weight: font::Weight::Medium, ..FONT };
pub const BOLD: Font = Font { weight: font::Weight::Bold, ..FONT };
/// Only for the app's name.
const NAME: Font =
    Font { weight: font::Weight::Bold, style: font::Style::Italic, ..Font::with_name("Alegreya") };

pub const TEXT: f32 = 16.0;
/// As high as buttons and fields are.
pub const HEIGHT: f32 = 44.0;

/// The app's colours. The green is behind everything, because skin stands out against it. Incognito,
/// it is nearly black, so that one can always see it.
pub fn theme(incognito: bool) -> Theme {
    let ground = if incognito { color!(0x17151d) } else { color!(0x14322b) };
    let panel = if incognito { color!(0x0b0a10) } else { color!(0x1c4138) };
    let palette = Palette {
        background: ground,
        text: color!(0xf6ece6),
        primary: color!(0xffa3b5),
        success: color!(0xb3c9bf),
        warning: color!(0xffd27a),
        danger: color!(0xffd27a),
    };
    let muted = color!(0xb3c9bf);
    Theme::custom_with_fn(
        if incognito { "Incognito" } else { "Curiosa" },
        palette,
        move |palette| {
            let mut colors = Extended::generate(palette);
            let on_primary = color!(0x2b1219);
            let panel = Pair { color: panel, text: palette.text };
            colors.background.weakest = panel;
            colors.background.weaker = panel;
            colors.background.weak = panel;
            for primary in [&mut colors.primary.base, &mut colors.primary.strong] {
                *primary = Pair { color: palette.primary, text: on_primary };
            }
            // Iced uses this as the colour of less important text.
            colors.secondary.base = Pair { color: muted, text: palette.background };
            colors
        },
    )
}

/// The colour of areas that are a little above the ground.
pub fn panel_color(theme: &Theme) -> Color {
    theme.extended_palette().background.weak.color
}

pub fn panel(theme: &Theme) -> container::Style {
    container::background(panel_color(theme)).color(theme.palette().text)
}

pub fn name<'a>(size: f32) -> Element<'a> {
    text("Curiosa").font(NAME).size(size).style(text::primary).into()
}

macro_rules! icons {
    ($($name:ident $file:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            fn bytes(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../icons/", $file, ".svg"))),*
                }
            }
        }
    };
}

icons! {
    Add "add"
    Back "back"
    Check "check"
    Close "close"
    Downloads "downloads"
    DragIndicator "drag_indicator"
    Fullscreen "fullscreen"
    History "history"
    Home "home"
    Incognito "incognito"
    LeaveFullscreen "leave_fullscreen"
    Like "like"
    Liked "liked"
    Link "link"
    Mute "mute"
    Pause "pause"
    Play "play"
    Playlists "playlists"
    Refresh "refresh"
    Search "search"
    Settings "settings"
    Shorts "shorts"
    SkipNext "skip_next"
    Subscriptions "subscriptions"
    Volume "volume"
}

/// An icon in the colour of the text that it stands with.
pub fn icon<'a>(icon: Icon, size: f32, color: fn(&Theme) -> Color) -> Svg<'a, Theme> {
    svg(svg::Handle::from_memory(icon.bytes()))
        .width(size)
        .height(size)
        .style(move |theme, _| svg::Style { color: Some(color(theme)) })
}

/// Only words, which turn pink while the mouse is over them.
pub fn plain(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.palette();
    let text_color = match status {
        button::Status::Hovered | button::Status::Pressed => palette.primary,
        button::Status::Active => palette.text,
        button::Status::Disabled => palette.text.scale_alpha(0.4),
    };
    button::Style { text_color, ..Default::default() }
}

/// A button that is only an icon.
pub fn icon_button<'a>(which: Icon, size: f32, color: fn(&Theme) -> Color) -> Button<'a> {
    let icon = container(icon(which, size, color)).center_y(Fill);
    button(icon).height(HEIGHT).padding([0, 4]).style(plain)
}

/// An icon with what it does.
pub fn action<'a>(which: Icon, words: impl text::IntoFragment<'a>) -> Button<'a> {
    let content = row![icon(which, 20.0, |theme| theme.palette().text), text(words)];
    button(content.spacing(10).align_y(Center).height(Fill)).height(HEIGHT).padding(0).style(plain)
}

/// Words on a coloured area, for [`primary`] and [`secondary`].
pub fn filled<'a>(words: impl text::IntoFragment<'a>, font: Font) -> Button<'a> {
    button(container(text(words).font(font)).center_y(Fill)).height(HEIGHT).padding([0, 16])
}

/// The most important button of a page.
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let primary = theme.extended_palette().primary.base;
    let alpha = match status {
        button::Status::Active => 1.0,
        button::Status::Disabled => 0.4,
        button::Status::Hovered | button::Status::Pressed => 0.85,
    };
    button::Style { text_color: primary.text, ..Default::default() }
        .with_background(primary.color.scale_alpha(alpha))
}

pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    plain(theme, status).with_background(panel_color(theme))
}

/// Pink words that do something.
pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.palette();
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let text_color = if hovered { palette.text } else { palette.primary };
    button::Style { text_color, ..Default::default() }
}

/// Dark enough for white words on top of any video.
pub fn over_video(_: &Theme) -> container::Style {
    container::background(Color::BLACK.scale_alpha(0.72)).color(Color::WHITE)
}

pub fn seek_slider(theme: &Theme, _: slider::Status) -> slider::Style {
    slider_style(theme.palette().primary, 7.0)
}

pub fn volume_slider(_: &Theme, _: slider::Status) -> slider::Style {
    slider_style(Color::WHITE, 4.0)
}

fn slider_style(color: Color, radius: f32) -> slider::Style {
    slider::Style {
        rail: slider::Rail {
            backgrounds: (color.into(), Color::WHITE.scale_alpha(0.3).into()),
            width: 4.0,
            border: Border::default(),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius },
            background: color.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

pub fn choices(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let palette = theme.extended_palette();
    let hovered = !matches!(status, pick_list::Status::Active);
    let text = if hovered { palette.primary.base.color } else { palette.background.base.text };
    pick_list::Style {
        text_color: text,
        placeholder_color: palette.secondary.base.color,
        handle_color: palette.secondary.base.color,
        background: panel_color(theme).into(),
        border: Border::default(),
    }
}

/// What a list of [`choices`] opens.
pub fn menu(theme: &Theme) -> menu::Style {
    let palette = theme.extended_palette();
    menu::Style {
        background: panel_color(theme).into(),
        border: Border { color: palette.background.base.color, width: 2.0, ..Default::default() },
        text_color: palette.background.base.text,
        selected_text_color: palette.primary.base.text,
        selected_background: palette.primary.base.color.into(),
        shadow: Shadow::default(),
    }
}

/// For the page that is open in the menu.
pub fn chosen(theme: &Theme, _: button::Status) -> button::Style {
    let primary = theme.extended_palette().primary.base;
    button::Style { text_color: primary.text, ..Default::default() }.with_background(primary.color)
}

pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let palette = theme.extended_palette();
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: palette.background.base.text,
        placeholder: if focused {
            palette.secondary.base.color.scale_alpha(0.6)
        } else {
            palette.secondary.base.color
        },
        value: palette.background.base.text,
        selection: palette.primary.base.color.scale_alpha(0.4),
    }
}

pub fn scrollbar(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let hovered = matches!(
        status,
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: true, .. }
            | scrollable::Status::Dragged { is_vertical_scrollbar_dragged: true, .. }
    );
    let palette = theme.extended_palette();
    style.vertical_rail.background = None;
    style.vertical_rail.scroller.border = border::rounded(0);
    style.vertical_rail.scroller.background =
        if hovered { palette.primary.base.color } else { palette.background.weak.color }.into();
    style
}

/// A thin bar that says how far something is.
pub fn progress<'a>(part: f32) -> Element<'a> {
    let part = (part.clamp(0.0, 1.0) * 1000.0) as u16;
    let bar = |portion, style: fn(&Theme) -> container::Style| {
        // A portion of 0 would be as wide as its content.
        (portion > 0)
            .then(|| container(space()).width(iced::FillPortion(portion)).height(4).style(style))
    };
    row![]
        .push(bar(part, |theme| container::background(theme.palette().primary)))
        .push(bar(1000 - part, |theme| {
            container::background(theme.palette().text.scale_alpha(0.15))
        }))
        .into()
}

pub fn heading<'a>(
    words: impl text::IntoFragment<'a>,
    size: f32,
) -> text::Text<'a, Theme, curiosa_video::Renderer> {
    text(words).size(size).font(BOLD).line_height(1.1)
}

/// Says something, with the first sentence in bold, and perhaps a button for it.
pub fn notice<'a>(words: &str, button: Option<Button<'a>>) -> Element<'a> {
    let (first, more) = crate::words::split(words);
    let words = row![text(first.to_owned()).font(BOLD)]
        .push((!more.is_empty()).then(|| text(more.to_owned())))
        .spacing(4)
        .wrap();
    let content = row![container(words).width(Fill)].push(button).spacing(18).align_y(Center);
    container(content).padding([4, 16]).width(Fill).style(panel).into()
}

/// Says how many videos a list of the library hides, if any.
pub fn hidden_ai<'a>(count: u32) -> Option<Element<'a>> {
    let words = crate::words::hidden_ai(count as usize)?;
    Some(text(words).style(text::secondary).into())
}

/// A button that is only words.
pub fn words_button<'a>(words: impl text::IntoFragment<'a>) -> Button<'a> {
    button(container(text(words)).center_y(Fill)).height(HEIGHT).padding(0).style(plain)
}

/// A field with an icon in front of it.
pub fn with_icon<'a>(which: Icon, field: impl Into<Element<'a>>) -> Element<'a> {
    let icon = icon(which, 20.0, |theme| theme.palette().text);
    let content = row![icon, field.into()].spacing(10).align_y(Center);
    container(content).padding([0, 14]).center_y(HEIGHT).style(panel).into()
}

/// Asks before something that can't be undone.
pub fn question<'a>(words: &str, yes: String, delete: Message, cancel: Message) -> Element<'a> {
    let (first, more) = crate::words::split(words);
    let words = column![text(first.to_owned()).font(BOLD), text(more.to_owned())].width(Fill);
    let cancel = words_button(l10n().cancel()).on_press(cancel);
    let delete = filled(yes, BOLD).style(primary).on_press(delete);
    let content = row![words, cancel, delete].spacing(18).align_y(Center);
    container(content).padding([10, 16]).width(Fill).style(panel).into()
}
