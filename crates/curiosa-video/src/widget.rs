use std::time::{Duration, Instant};

use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, renderer};
use iced::{Color, Length, Pixels, Point, Rectangle, Size, alignment, window};

use crate::{Element, Renderer, State, Video};

/// Shows a [`Video`]. It fills the space it gets, with black bars if the shapes differ.
///
/// It is black while the video loads and after it failed. What is drawn after it, such as the next
/// layer of a `stack`, appears on top.
///
/// A video can only be in one place at a time. If it is in several, the last one counts.
pub fn video(video: &Video) -> VideoView<'_> {
    VideoView { video, width: Length::Fill, height: Length::Fill, app_scale: 1.0, subtitles: true }
}

/// The widget that [`video()`] creates.
#[derive(Debug)]
pub struct VideoView<'a> {
    video: &'a Video,
    width: Length,
    height: Length,
    app_scale: f32,
    subtitles: bool,
}

impl VideoView<'_> {
    /// Sets the width.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Sets the height.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// If the app sets a `scale_factor` of its own in Iced, this has to be the same number.
    /// The scale of the display is already taken care of.
    pub fn app_scale(mut self, scale: f32) -> Self {
        self.app_scale = scale;
        self
    }

    /// Whether it draws the subtitles. Without this, the app can draw [`Video::subtitle`] itself.
    pub fn draw_subtitles(mut self, draw: bool) -> Self {
        self.subtitles = draw;
        self
    }
}

impl<Message, Theme> Widget<Message, Theme, Renderer> for VideoView<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Black changes to the picture, also in an app that does not listen to the events.
        if let iced::Event::Window(window::Event::RedrawRequested(_)) = event
            && layout.bounds().intersects(viewport) // Otherwise it does not load.
            && self.video.state() == State::Loading
        {
            shell.request_redraw_at(Instant::now() + Duration::from_millis(50));
        }
        // New lines come with an event, but nothing else tells when one has to go.
        if let iced::Event::Window(window::Event::RedrawRequested(_)) = event
            && self.subtitles
            && let Some((_, Some(left))) = self.video.subtitle_until()
        {
            shell.request_redraw_at(Instant::now() + left);
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // Scrolled out of sight.
        let Some(clip) = layout.bounds().intersection(viewport) else { return };
        renderer.draw_video(self.video, layout.bounds(), clip, self.app_scale);
        if self.subtitles
            && let Some(text) = self.video.subtitle()
        {
            draw_subtitle(renderer, text, layout.bounds(), clip);
        }
    }
}

impl<'a, Message: 'a, Theme: 'a> From<VideoView<'a>> for Element<'a, Message, Theme> {
    fn from(view: VideoView<'a>) -> Self {
        Self::new(view)
    }
}

/// Draws white text with a black outline.
fn draw_subtitle(renderer: &mut Renderer, content: String, bounds: Rectangle, clip: Rectangle) {
    let size = (bounds.height * 0.05).clamp(12.0, 48.0);
    let margin = bounds.height * 0.05;
    let text = text::Text {
        content,
        bounds: Size::new(bounds.width * 0.9, bounds.height),
        size: Pixels(size),
        line_height: text::LineHeight::default(),
        font: renderer.default_font(),
        align_x: text::Alignment::Center,
        align_y: alignment::Vertical::Bottom,
        // Subtitles can be in any language.
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::Word,
    };
    let anchor = Point::new(bounds.center_x(), bounds.y + bounds.height - margin);
    let outline = (size / 16.0).max(1.0);
    let sides = [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0)];
    let sides = sides.into_iter().chain(sides.map(|(x, y)| (-x, -y)));
    // In layers, because the hole is in one too, and text in the same layer has no certain order.
    renderer.with_layer(clip, |renderer| {
        for (x, y) in sides {
            let place = Point::new(anchor.x + x * outline, anchor.y + y * outline);
            renderer.fill_text(text.clone(), place, Color::BLACK, clip);
        }
    });
    renderer.with_layer(clip, |renderer| {
        renderer.fill_text(text, anchor, Color::WHITE, clip);
    });
}
