//! Notices when the compositor would turn off the screen.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};

pub struct Idle {
    queue: EventQueue<State>,
    state: State,
}

struct State {
    idle: bool,
}

impl Idle {
    /// Nobody did anything if there was no input for this long, unless a window prevents it.
    pub fn new(socket: &Path, timeout: Duration) -> Self {
        let connection = Connection::from_socket(UnixStream::connect(socket).unwrap()).unwrap();
        let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
        let notifier: ExtIdleNotifierV1 = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
        let seat: WlSeat = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
        notifier.get_idle_notification(timeout.as_millis() as u32, &seat, &queue.handle(), ());
        Self { queue, state: State { idle: false } }
    }

    /// Whether that happens within this time.
    pub fn within(&mut self, time: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < time && !self.state.idle {
            self.queue.roundtrip(&mut self.state).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        self.state.idle
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.idle = matches!(event, ext_idle_notification_v1::Event::Idled);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ExtIdleNotifierV1);
delegate_noop!(State: ignore WlSeat);
