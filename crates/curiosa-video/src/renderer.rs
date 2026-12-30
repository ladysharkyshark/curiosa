use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use iced::advanced::graphics::compositor::{self, Information, SurfaceError};
use iced::advanced::graphics::{self, Shell, Viewport, mesh};
#[cfg(feature = "svg")]
use iced::advanced::svg;
use iced::advanced::{image, renderer, text};
use iced::widget::shader::Primitive;
use iced::{Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation};
use iced_wgpu::primitive;
use raw_window_handle::HasWindowHandle;

use crate::color;
use crate::hole::Hole;
use crate::player::{Error, Player};
use crate::wayland::{Area, Display, Rect};
use crate::{State, Video};

type Inner = iced::Renderer;
type InnerCompositor = <Inner as compositor::Default>::Compositor;

/// Iced's own renderer, which also remembers where the videos are.
pub struct Renderer {
    inner: Inner,
    /// The last one applies to everything that is drawn, and includes the ones before it.
    transformations: Vec<Transformation>,
    placements: Vec<Placement>,
}

struct Placement {
    player: Arc<Player>,
    bounds: Rectangle,
    app_scale: f32,
}

impl Renderer {
    fn new(inner: Inner) -> Self {
        Self { inner, transformations: Vec::new(), placements: Vec::new() }
    }

    fn transformation(&self) -> Transformation {
        self.transformations.last().copied().unwrap_or(Transformation::IDENTITY)
    }

    /// Only draws within `clip`, because a new layer does not know the limits of the one around it.
    pub(crate) fn draw_video(
        &mut self,
        video: &Video,
        bounds: Rectangle,
        clip: Rectangle,
        app_scale: f32,
    ) {
        use iced::advanced::Renderer as _;
        use primitive::Renderer as _;

        // Within a layer, primitives are drawn after all backgrounds, but the order is only certain
        // between layers.
        self.with_layer(clip, |renderer| {
            if matches!(video.state(), State::Loading | State::Failed) {
                // There is no picture, so a hole would show the desktop.
                let quad = renderer::Quad { bounds, ..Default::default() };
                renderer.inner.fill_quad(quad, Color::BLACK);
            } else {
                renderer.inner.draw_primitive(bounds, Hole);
            }
        });

        let player = Arc::clone(video.player());
        self.placements.retain(|placement| !Arc::ptr_eq(&placement.player, &player));
        self.placements.push(Placement {
            player,
            bounds: bounds * self.transformation(),
            app_scale,
        });
    }
}

/// Iced's own compositor, which also places the videos beneath the windows.
pub struct Compositor {
    inner: InnerCompositor,
    // Kept if it fails, so that each video can report it.
    display: Result<Arc<Display>, Error>,
}

/// The surface of a window.
pub struct Surface {
    inner: <InnerCompositor as graphics::Compositor>::Surface,
    /// Iced's surface holds the same handle, so this does not keep the window open for longer.
    window: Box<dyn HasWindowHandle>,
    /// No two windows have the same one, even after closing.
    id: u64,
    /// The videos in the last frame.
    videos: Vec<Weak<Player>>,
}

impl graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = Surface;

    async fn with_backend(
        settings: graphics::Settings,
        display: impl compositor::Display + Clone,
        compatible_window: impl compositor::Window + Clone,
        shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        let inner = InnerCompositor::with_backend(
            settings,
            display.clone(),
            compatible_window,
            shell,
            backend,
        )
        .await?;
        let display = Display::new(display).map(Arc::new);
        if let Ok(display) = &display {
            color::remember(display);
        }
        Ok(Self { inner, display })
    }

    fn create_renderer(&self) -> Renderer {
        Renderer::new(self.inner.create_renderer())
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Surface {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Surface {
            inner: self.inner.create_surface(window.clone(), width, height),
            window: Box::new(window),
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            videos: Vec::new(),
        }
    }

    fn configure_surface(&mut self, surface: &mut Surface, width: u32, height: u32) {
        self.inner.configure_surface(&mut surface.inner, width, height);
    }

    fn information(&self) -> Information {
        self.inner.information()
    }

    fn load_font(&mut self, font: Cow<'static, [u8]>) {
        self.inner.load_font(font);
    }

    fn present(
        &mut self,
        renderer: &mut Renderer,
        surface: &mut Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), SurfaceError> {
        let mut removed: Vec<_> = surface.videos.drain(..).filter_map(|v| v.upgrade()).collect();
        removed.retain(|old| !renderer.placements.iter().any(|new| Arc::ptr_eq(&new.player, old)));
        let mut unsettled = Vec::new();
        for Placement { player, bounds, app_scale } in &renderer.placements {
            let area = area(*bounds, viewport.logical_size(), *app_scale);
            if player.place(&self.display, surface.id, &*surface.window, area) {
                unsettled.push(player);
            }
            player.stay_awake(&self.display, surface.id, &*surface.window);
            surface.videos.push(Arc::downgrade(player));
        }

        // This commits the window's surface, which applies the changes above in the same frame.
        let result = self.inner.present(
            &mut renderer.inner,
            &mut surface.inner,
            viewport,
            background_color,
            on_pre_present,
        );
        for player in unsettled {
            player.settle();
        }
        for player in removed {
            player.hide(surface.id);
        }
        result
    }

    fn screenshot(
        &mut self,
        renderer: &mut Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        self.inner.screenshot(&mut renderer.inner, viewport, background_color)
    }
}

/// Converts to whole surface coordinates, and cuts off what is outside the window.
fn area(bounds: Rectangle, window: Size, app_scale: f32) -> Area {
    let edge = |position: f32| (position * app_scale).round();
    let (left, right) = (edge(bounds.x), edge(bounds.x + bounds.width));
    let (top, bottom) = (edge(bounds.y), edge(bounds.y + bounds.height));
    let rect = |left: f32, top: f32, right: f32, bottom: f32| {
        let [x, y, width, height] = [left, top, right - left, bottom - top].map(|n| n as i32);
        Rect { x, y, width, height }
    };
    let across = |x: f32| x.clamp(0.0, edge(window.width));
    let down = |y: f32| y.clamp(0.0, edge(window.height));
    Area {
        video: rect(left, top, right, bottom),
        visible: rect(across(left), down(top), across(right), down(bottom)),
    }
}

// Everything below passes the call on to Iced's renderer.

impl compositor::Default for Renderer {
    type Compositor = Compositor;
}

impl renderer::Renderer for Renderer {
    fn start_layer(&mut self, bounds: Rectangle) {
        self.inner.start_layer(bounds);
    }

    fn end_layer(&mut self) {
        self.inner.end_layer();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.transformations.push(self.transformation() * transformation);
        self.inner.start_transformation(transformation);
    }

    fn end_transformation(&mut self) {
        self.transformations.pop();
        self.inner.end_transformation();
    }

    fn fill_quad(&mut self, quad: renderer::Quad, background: impl Into<Background>) {
        self.inner.fill_quad(quad, background);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.transformations.clear();
        self.placements.clear();
        self.inner.reset(new_bounds);
    }

    fn allocate_image(
        &mut self,
        handle: &image::Handle,
        callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
        self.inner.allocate_image(handle, callback);
    }
}

impl text::Renderer for Renderer {
    type Font = <Inner as text::Renderer>::Font;
    type Paragraph = <Inner as text::Renderer>::Paragraph;
    type Editor = <Inner as text::Renderer>::Editor;

    const ICON_FONT: Font = Inner::ICON_FONT;
    const CHECKMARK_ICON: char = Inner::CHECKMARK_ICON;
    const ARROW_DOWN_ICON: char = Inner::ARROW_DOWN_ICON;
    const SCROLL_UP_ICON: char = Inner::SCROLL_UP_ICON;
    const SCROLL_DOWN_ICON: char = Inner::SCROLL_DOWN_ICON;
    const SCROLL_LEFT_ICON: char = Inner::SCROLL_LEFT_ICON;
    const SCROLL_RIGHT_ICON: char = Inner::SCROLL_RIGHT_ICON;
    const ICED_LOGO: char = Inner::ICED_LOGO;

    fn default_font(&self) -> Font {
        self.inner.default_font()
    }

    fn default_size(&self) -> Pixels {
        self.inner.default_size()
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.inner.fill_paragraph(text, position, color, clip_bounds);
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.inner.fill_editor(editor, position, color, clip_bounds);
    }

    fn fill_text(
        &mut self,
        text: text::Text<String, Font>,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.inner.fill_text(text, position, color, clip_bounds);
    }
}

impl graphics::text::Renderer for Renderer {
    fn fill_raw(&mut self, raw: graphics::text::Raw) {
        self.inner.fill_raw(raw);
    }
}

#[cfg(feature = "image")]
impl image::Renderer for Renderer {
    type Handle = image::Handle;

    fn load_image(&self, handle: &image::Handle) -> Result<image::Allocation, image::Error> {
        self.inner.load_image(handle)
    }

    fn measure_image(&self, handle: &image::Handle) -> Option<Size<u32>> {
        self.inner.measure_image(handle)
    }

    fn draw_image(&mut self, image: image::Image, bounds: Rectangle, clip_bounds: Rectangle) {
        self.inner.draw_image(image, bounds, clip_bounds);
    }
}

#[cfg(feature = "svg")]
impl svg::Renderer for Renderer {
    fn measure_svg(&self, handle: &svg::Handle) -> Size<u32> {
        self.inner.measure_svg(handle)
    }

    fn draw_svg(&mut self, svg: svg::Svg, bounds: Rectangle, clip_bounds: Rectangle) {
        self.inner.draw_svg(svg, bounds, clip_bounds);
    }
}

impl mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: graphics::Mesh) {
        self.inner.draw_mesh(mesh);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        self.inner.draw_mesh_cache(cache);
    }
}

impl primitive::Renderer for Renderer {
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl Primitive) {
        self.inner.draw_primitive(bounds, primitive);
    }
}

#[cfg(feature = "canvas")]
impl graphics::geometry::Renderer for Renderer {
    type Geometry = <Inner as graphics::geometry::Renderer>::Geometry;
    type Frame = <Inner as graphics::geometry::Renderer>::Frame;

    fn new_frame(&self, bounds: Rectangle) -> Self::Frame {
        self.inner.new_frame(bounds)
    }

    fn draw_geometry(&mut self, geometry: Self::Geometry) {
        self.inner.draw_geometry(geometry);
    }
}

impl renderer::Headless for Renderer {
    async fn new(default_font: Font, default_size: Pixels, backend: Option<&str>) -> Option<Self> {
        <Inner as renderer::Headless>::new(default_font, default_size, backend).await.map(Self::new)
    }

    fn name(&self) -> String {
        self.inner.name()
    }

    fn screenshot(&mut self, size: Size<u32>, scale_factor: f32, background: Color) -> Vec<u8> {
        renderer::Headless::screenshot(&mut self.inner, size, scale_factor, background)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(800.0, 600.0);

    fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle { x, y, width, height }
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn edges_are_rounded() {
        // Rounding the width by itself would leave a gap before a neighbour at 100.6.
        let video = rect(10, 0, 91, 20);
        assert_eq!(
            area(rectangle(10.4, 0.0, 90.2, 20.0), WINDOW, 1.0),
            Area { video, visible: video }
        );
    }

    #[test]
    fn only_inside_the_window() {
        assert_eq!(
            area(rectangle(-50.0, 500.0, 200.0, 200.0), WINDOW, 1.0),
            Area { video: rect(-50, 500, 200, 200), visible: rect(0, 500, 150, 100) }
        );
        assert_eq!(area(rectangle(0.0, -300.0, 200.0, 200.0), WINDOW, 1.0).visible.height, 0);
    }

    #[test]
    fn scaled_app() {
        // The window is as large as before, but the app sees half of the size.
        assert_eq!(
            area(rectangle(10.0, 10.0, 1000.0, 20.0), Size::new(400.0, 300.0), 2.0),
            Area { video: rect(20, 20, 2000, 40), visible: rect(20, 20, 780, 40) }
        );
    }
}
