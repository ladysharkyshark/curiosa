use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Widget, layout, mouse, renderer};
use iced::{Length, Rectangle, Size};

use crate::{Element, Renderer, Video};

/// Shows a [`Video`]. It fills the space it gets, with black bars if the shapes differ.
///
/// A video can only be in one place at a time. If it is in several, the last one counts.
pub fn video(video: &Video) -> VideoView<'_> {
    VideoView { video, width: Length::Fill, height: Length::Fill, app_scale: 1.0 }
}

/// The widget that [`video()`] creates.
#[derive(Debug)]
pub struct VideoView<'a> {
    video: &'a Video,
    width: Length,
    height: Length,
    app_scale: f32,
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

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        renderer.draw_video(self.video, layout.bounds(), self.app_scale);
    }
}

impl<'a, Message: 'a, Theme: 'a> From<VideoView<'a>> for Element<'a, Message, Theme> {
    fn from(view: VideoView<'a>) -> Self {
        Self::new(view)
    }
}
