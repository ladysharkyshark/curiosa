//! The Wayland surface that a video is shown on, and GStreamer's sink for it.
//!
//! This is the only module with `unsafe` code. These things have to hold, and nothing outside of
//! this module can break them:
//!
//! 1. The connection to the compositor stays open for as long as anything uses it. [`Display`] owns a
//!    clone of the handle that Iced gave us, which keeps the connection open, and drops it last.
//!    Every [`Stage`] keeps its [`Display`] alive. Iced's own order of dropping things does not
//!    matter, which is important because after an error it closes the connection before it drops
//!    the state of the app. Tested by `compositor_dies`.
//! 2. The connection and our surface outlive GStreamer's use of them. The sink owns a reference to
//!    its [`Stage`], which GLib only releases after the sink has stopped its threads and destroyed
//!    its own Wayland objects. It does not matter who else still holds the sink. Tested by
//!    `the_sink_keeps_the_stage`.
//! 3. The window is alive when we use its surface. A borrowed handle guarantees that. The window
//!    may close later, because Wayland allows a subsurface to outlive its parent, and then no longer
//!    shows it. Tested by `close_window`.
#![allow(unsafe_code)]

use std::os::fd::AsFd;
use std::sync::{Arc, OnceLock};

use gstreamer as gst;
use gstreamer::glib;
use gstreamer::prelude::*;
use gstreamer_video::prelude::*;
use iced::advanced::graphics::compositor;
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry,
    wl_shm, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::color_representation::v1::client::{
    wp_color_representation_manager_v1::{self, WpColorRepresentationManagerV1},
    wp_color_representation_surface_v1::{Coefficients, Range},
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use crate::color::ColorSupport;
use crate::player::{Error, ErrorKind};

/// A rectangle in the coordinates of the window's surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The smallest rectangle around both.
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Self { x, y, width: right - x, height: bottom - y }
    }
}

/// The place of a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    /// All of it, also outside the window.
    pub video: Rect,
    /// The part inside the window.
    pub visible: Rect,
}

/// The connection to the compositor, shared with Iced.
pub(crate) struct Display {
    // Dropped in this order: `owner` keeps the connection open for the others.
    transparent: WlBuffer,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    /// Not every compositor has it.
    idle: Option<ZwpIdleInhibitManagerV1>,
    queue: QueueHandle<Events>,
    connection: Connection,
    owner: Box<dyn compositor::Display>,
    /// Whether the compositor says that it understands BT.709 with limited range. Some offer the protocol,
    /// but not these colors.
    pub knows_bt709: bool,
    /// Filled by [`color_support`](crate::color_support).
    pub color_support: OnceLock<ColorSupport>,
}

impl Display {
    pub fn new(owner: impl compositor::Display) -> Result<Self, Error> {
        let not_wayland = || Error::new(ErrorKind::NotWayland, "the window is not on Wayland");
        let owner: Box<dyn compositor::Display> = Box::new(owner);

        let handle = owner.display_handle().map_err(|_| not_wayland())?;
        let RawDisplayHandle::Wayland(handle) = handle.as_raw() else {
            return Err(not_wayland());
        };
        // SAFETY: The pointer is a valid `wl_display` for as long as `owner` lives, which is what a
        // `HasDisplayHandle` promises. The backend is dropped before `owner`: here because it was
        // declared later, and in `Display` because of the order of its fields. No clone of it leaves
        // `Display`.
        let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);

        let setup = || -> Result<_, Box<dyn std::error::Error>> {
            // The queue is never dispatched after this function, because we need no later events.
            // libwayland destroys it with the connection.
            let (globals, mut events) = registry_queue_init::<Events>(&connection)?;
            let queue = events.handle();
            let mut told = Events::default();
            let colors = globals.bind::<WpColorRepresentationManagerV1, _, _>(&queue, 1..=1, ());
            if let Ok(colors) = colors {
                events.roundtrip(&mut told)?;
                colors.destroy();
            }
            let compositor: WlCompositor = globals.bind(&queue, 4..=4, ())?;
            let subcompositor = globals.bind(&queue, 1..=1, ())?;
            let idle = globals.bind(&queue, 1..=1, ()).ok();
            let shm: WlShm = globals.bind(&queue, 1..=1, ())?;

            // One pixel, which starts as zeroes.
            let file = rustix::fs::memfd_create("curiosa-video", rustix::fs::MemfdFlags::CLOEXEC)?;
            rustix::fs::ftruncate(&file, 4)?;
            let pool = shm.create_pool(file.as_fd(), 4, &queue, ());
            let transparent = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Argb8888, &queue, ());
            pool.destroy();
            Ok((transparent, compositor, subcompositor, idle, queue, told.knows_bt709))
        };
        let (transparent, compositor, subcompositor, idle, queue, knows_bt709) =
            setup().map_err(|error| Error::new(ErrorKind::Display, error.to_string()))?;

        Ok(Self {
            transparent,
            compositor,
            subcompositor,
            idle,
            queue,
            connection,
            owner,
            knows_bt709,
            color_support: OnceLock::new(),
        })
    }

    /// Creates a `waylandsink` that knows this connection, but no surface yet.
    pub fn sink(self: &Arc<Self>) -> Result<gst::Element, Error> {
        let sink = gst::ElementFactory::make("waylandsink").build().map_err(|_| {
            Error::new(ErrorKind::MissingPlugin, "GStreamer has no waylandsink plugin")
        })?;

        // SAFETY: Nothing reads this key, so its type cannot be mistaken. The data may be dropped on
        // any thread, because `Display` is `Send` and `Sync`, which `assert_shareable` checks. GLib
        // drops it in `g_object_finalize`, after the sink has destroyed its own Wayland objects.
        unsafe { sink.set_data("curiosa-display", Arc::clone(self)) };

        let mut context = gst::Context::new("GstWaylandDisplayHandleContextType", true);
        // `Display::new` already checked the kind of handle.
        let Ok(RawDisplayHandle::Wayland(handle)) =
            self.owner.display_handle().map(|handle| handle.as_raw())
        else {
            return Err(Error::new(ErrorKind::NotWayland, "the window is not on Wayland"));
        };
        let mut pointer = glib::Value::from_type(glib::Type::POINTER);
        // SAFETY: The value was just created with the pointer type. A `wl_display` may be used from
        // any thread, so the value can be sent to one.
        let pointer: glib::SendValue = unsafe {
            glib::gobject_ffi::g_value_set_pointer(
                glib::translate::ToGlibPtrMut::to_glib_none_mut(&mut pointer).0,
                handle.display.as_ptr(),
            );
            glib::translate::UnsafeFrom::unsafe_from(pointer.into_raw())
        };
        context
            .get_mut()
            .expect("nothing else has the new context")
            .structure_mut()
            .set_value("display", pointer);
        // Only the sink gets it. A pipeline would keep the pointer for longer than the sink lives.
        sink.set_context(&context);
        Ok(sink)
    }
}

/// Lends the surface of a window.
fn with_surface<T>(
    display: &Display,
    window: WindowHandle<'_>,
    using: impl FnOnce(&WlSurface) -> T,
) -> Result<T, Error> {
    let RawWindowHandle::Wayland(handle) = window.as_raw() else {
        return Err(Error::new(ErrorKind::NotWayland, "the window is not on Wayland"));
    };
    let invalid = |_| Error::new(ErrorKind::Display, "the window has an invalid surface");
    // SAFETY: `window` borrows the window, so its pointer is a valid `wl_surface` during this call.
    // The proxy made from it is only lent to `using`, and nobody else's code runs there.
    let surface =
        unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) }
            .map_err(invalid)?;
    let surface = WlSurface::from_id(&display.connection, surface).map_err(invalid)?;
    Ok(using(&surface))
}

/// Keeps the screen on while a window is visible, until it is dropped. The window may close before.
pub(crate) struct Awake {
    inhibitor: Option<ZwpIdleInhibitorV1>,
    display: Arc<Display>,
}

impl Awake {
    pub fn new(display: Arc<Display>, window: WindowHandle<'_>) -> Result<Self, Error> {
        // On the window and not on our surface, because a video covers that, and niri then thinks that
        // it doesn't matter.
        let inhibitor = with_surface(&display, window, |window| {
            let idle = display.idle.as_ref()?;
            Some(idle.create_inhibitor(window, &display.queue, ()))
        })?;
        let _ = display.connection.flush();
        Ok(Self { inhibitor, display })
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(inhibitor) = &self.inhibitor {
            inhibitor.destroy();
            let _ = self.display.connection.flush();
        }
    }
}

/// Our surface beneath a window. GStreamer's sink puts its own surfaces on it.
pub(crate) struct Stage {
    subsurface: WlSubsurface,
    surface: WlSurface,
    display: Arc<Display>,
}

impl Stage {
    pub fn new(display: Arc<Display>, window: WindowHandle<'_>) -> Result<Arc<Self>, Error> {
        let (surface, subsurface) = with_surface(&display, window, |parent| {
            let surface = display.compositor.create_surface(&display.queue, ());
            let subsurface =
                display.subcompositor.get_subsurface(&surface, parent, &display.queue, ());
            subsurface.place_below(parent);
            (surface, subsurface)
        })?;
        // It stays in the corner of the window, and only GStreamer's surfaces on it move. If it moved
        // itself, that would wait for the window's next frame, but a new size of the video does not.
        // Niri 26.04 also ignored it until this surface changed too.
        // Frames appear when they are ready, instead of when Iced draws. This must stay on: turning
        // it off for a moment while resizing would keep the sizes in step with the window, but then
        // the compositor can hold back a frame for good, and GStreamer waits for it forever.
        subsurface.set_desync();
        let nothing = display.compositor.create_region(&display.queue, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();

        Ok(Arc::new(Self { subsurface, surface, display }))
    }

    /// Creates a `waylandsink` that shows its video on this surface.
    ///
    /// Its size has to be set with `set_render_rectangle` before it gets a frame.
    pub fn sink(self: &Arc<Self>) -> Result<gst::Element, Error> {
        let sink = self.display.sink()?;
        let overlay = sink
            .dynamic_cast_ref::<gstreamer_video::VideoOverlay>()
            .ok_or_else(|| Error::new(ErrorKind::MissingPlugin, "waylandsink has no overlay"))?;

        // SAFETY: Nothing reads this key, so its type cannot be mistaken. The data may be dropped on
        // any thread, because `Stage` is `Send` and `Sync`, which `assert_shareable` checks.
        // GLib drops it in `g_object_finalize`, the last step of finalizing the sink.
        // `gst_wayland_sink_finalize` runs before that, and stops GStreamer's display thread and
        // destroys its Wayland objects.
        unsafe { sink.set_data("curiosa-stage", Arc::clone(self)) };

        // SAFETY: The surface is a valid `wl_surface` on the display that the sink just got, and both
        // stay valid for as long as the sink lives, because of the data that was set above.
        unsafe { overlay.set_window_handle(self.surface.id().as_ptr() as usize) };
        Ok(sink)
    }

    pub fn show(&self) {
        // Without a buffer of its own, everything on the surface would stay hidden.
        self.surface.attach(Some(&self.display.transparent), 0, 0);
        self.surface.commit();
    }

    /// Applies the new position of GStreamer's surfaces.
    pub fn commit(&self) {
        self.surface.commit();
        self.flush();
    }

    pub fn hide(&self) {
        self.surface.attach(None, 0, 0);
        self.surface.commit();
        self.flush();
    }

    pub fn flush(&self) {
        // It only fails if the connection is broken. Iced notices that itself.
        let _ = self.display.connection.flush();
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.subsurface.destroy();
        self.surface.destroy();
        self.flush();
    }
}

const fn assert_shareable<T: Send + Sync>() {}
const _: () = assert_shareable::<Stage>();
const _: () = assert_shareable::<Display>();

/// What the compositor told us.
#[derive(Default)]
struct Events {
    knows_bt709: bool,
}

impl Dispatch<WpColorRepresentationManagerV1, ()> for Events {
    fn event(
        events: &mut Self,
        _: &WpColorRepresentationManagerV1,
        event: wp_color_representation_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_color_representation_manager_v1::Event;
        if let Event::SupportedCoefficientsAndRanges {
            coefficients: WEnum::Value(Coefficients::Bt709),
            range: WEnum::Value(Range::Limited),
        } = event
        {
            events.knows_bt709 = true;
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Events: ignore WlBuffer);
delegate_noop!(Events: ignore WlShm);
delegate_noop!(Events: ignore WlSurface);
delegate_noop!(Events: WlCompositor);
delegate_noop!(Events: WlRegion);
delegate_noop!(Events: WlShmPool);
delegate_noop!(Events: WlSubcompositor);
delegate_noop!(Events: WlSubsurface);
delegate_noop!(Events: ZwpIdleInhibitManagerV1);
delegate_noop!(Events: ZwpIdleInhibitorV1);

#[cfg(test)]
#[path = "../tests/headless/weston.rs"]
mod weston;

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};

    use raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, WaylandDisplayHandle, WaylandWindowHandle,
    };

    use super::weston::Weston;
    use super::*;

    /// Stands in for the handle that Iced gives us. It closes the connection when it is dropped.
    struct Owner {
        connection: Connection,
        closed: Arc<AtomicBool>,
    }

    impl HasDisplayHandle for Owner {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            let display = NonNull::new(self.connection.backend().display_ptr()).unwrap();
            // SAFETY: `self.connection` keeps the display open.
            Ok(unsafe {
                DisplayHandle::borrow_raw(WaylandDisplayHandle::new(display.cast()).into())
            })
        }
    }

    impl Drop for Owner {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn asks_the_compositor_for_its_colors() {
        let support = |weston: &Weston| {
            let connection =
                Connection::from_socket(UnixStream::connect(weston.socket()).unwrap()).unwrap();
            let owner = Owner { connection, closed: Arc::default() };
            let display = Arc::new(Display::new(owner).unwrap());
            crate::color::remember(&display);
            crate::color_support().unwrap()
        };
        assert_eq!(support(&Weston::desktop()), ColorSupport::Native);
        // Niri 26.04 doesn't have the protocol. The rest depends on the GPU.
        assert_ne!(support(&Weston::with_niri()), ColorSupport::Native);
        assert_eq!(crate::color_support(), None);
    }

    #[test]
    fn the_sink_keeps_the_stage() {
        gst::init().unwrap();
        let weston = Weston::desktop();
        let connection =
            Connection::from_socket(UnixStream::connect(weston.socket()).unwrap()).unwrap();
        let (globals, queue) = registry_queue_init::<Events>(&connection).unwrap();
        let compositor: WlCompositor = globals.bind(&queue.handle(), 4..=4, ()).unwrap();
        let window = compositor.create_surface(&queue.handle(), ());

        let closed = Arc::new(AtomicBool::new(false));
        let owner = Owner { connection: connection.clone(), closed: Arc::clone(&closed) };
        let display = Arc::new(Display::new(owner).unwrap());
        let handle =
            WaylandWindowHandle::new(NonNull::new(window.id().as_ptr()).unwrap().cast()).into();
        // SAFETY: `window` lives until the end of this test.
        let handle = unsafe { WindowHandle::borrow_raw(handle) };
        let stage = Stage::new(display, handle).unwrap();
        let sink = stage.sink().unwrap();
        let overlay = sink.dynamic_cast_ref::<gstreamer_video::VideoOverlay>().unwrap();
        overlay.set_render_rectangle(0, 0, 100, 100).unwrap();

        // Only the sink is left, and everything else that uses the connection is gone.
        drop((stage, window, compositor, queue, globals, connection));
        let source = gst::ElementFactory::make("videotestsrc").build().unwrap();
        let pipeline = gst::Pipeline::new();
        pipeline.add_many([&source, &sink]).unwrap();
        source.link(&sink).unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let (result, state, _) = pipeline.state(gst::ClockTime::from_seconds(20));
        assert_eq!((result.is_ok(), state), (true, gst::State::Playing));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!closed.load(Ordering::SeqCst));

        pipeline.set_state(gst::State::Null).unwrap();
        drop((source, pipeline));
        assert!(!closed.load(Ordering::SeqCst));
        drop(sink);
        assert!(closed.load(Ordering::SeqCst));
    }
}
