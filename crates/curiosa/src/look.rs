//! Colours, fonts, icons and the shapes of small things.

use iced::theme::Palette;
use iced::theme::palette::{Extended, Pair};
use iced::widget::{Svg, button, container, row, scrollable, slider, svg, text, text_input};
use iced::{Border, Center, Color, Fill, Font, Theme, border, color, font};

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

/// The app's colours. The green is behind everything, because skin stands out against it.
pub fn theme() -> Theme {
    let palette = Palette {
        background: color!(0x14322b),
        text: color!(0xf6ece6),
        primary: color!(0xffa3b5),
        success: color!(0xb3c9bf),
        warning: color!(0xffd27a),
        danger: color!(0xffd27a),
    };
    let panel = color!(0x1c4138);
    let muted = color!(0xb3c9bf);
    Theme::custom_with_fn("Curiosa", palette, move |palette| {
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
    })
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
    Fullscreen "fullscreen"
    Home "home"
    LeaveFullscreen "leave_fullscreen"
    Link "link"
    Mute "mute"
    Pause "pause"
    Play "play"
    Search "search"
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
pub fn action<'a>(which: Icon, words: &'a str) -> Button<'a> {
    let content = row![icon(which, 20.0, |theme| theme.palette().text), text(words)];
    button(content.spacing(10).align_y(Center).height(Fill)).height(HEIGHT).padding(0).style(plain)
}

/// Words on a coloured area, for [`primary`] and [`secondary`].
pub fn filled<'a>(words: &'a str, font: Font) -> Button<'a> {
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
