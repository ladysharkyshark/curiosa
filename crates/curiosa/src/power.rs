//! Whether the computer should save power: its power mode, and whether it runs on battery.

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

use futures::{StreamExt, stream};
use zbus::{Connection, Proxy};

/// The power mode, as the service `power-profiles-daemon` tells it. Others that offer the same
/// interface, such as TuneD's, work too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The service isn't there, or can't be asked.
    Unknown,
    Saving,
    Other,
}

/// The whole app is on the same computer, so there is only one. [`follow`] changes it.
static MODE: AtomicU8 = AtomicU8::new(Mode::Unknown as u8);

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        mode if mode == Mode::Saving as u8 => Mode::Saving,
        mode if mode == Mode::Other as u8 => Mode::Other,
        _ => Mode::Unknown,
    }
}

/// Keeps [`mode`] up to date, and calls `changed` after every change. Returns if the system has no bus.
pub async fn follow(mut changed: impl FnMut()) {
    let result = match Connection::system().await {
        Ok(connection) => {
            let tell = |mode: Mode| {
                if MODE.swap(mode as u8, Ordering::Relaxed) != mode as u8 {
                    log::info!("power mode: {mode:?}");
                    changed();
                }
            };
            follow_on(&connection, tell).await
        }
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        log::info!("the power mode is unknown: {error}");
    }
}

async fn follow_on(connection: &Connection, mut tell: impl FnMut(Mode)) -> zbus::Result<()> {
    enum Change {
        Mode,
        Service(bool),
    }
    loop {
        let name = "org.freedesktop.UPower.PowerProfiles";
        let proxy =
            Proxy::new(connection, name, "/org/freedesktop/UPower/PowerProfiles", name).await?;
        let service = proxy.receive_owner_changed().await?;
        let mode = proxy.receive_property_changed::<String>("ActiveProfile").await;
        // This also starts the service, if the system can do that.
        tell(ask(&proxy).await);
        let service = service.map(|owner| Change::Service(owner.is_some()));
        let mut changes = stream::select(mode.map(|_| Change::Mode), service);
        loop {
            match changes.next().await {
                Some(Change::Mode) => tell(ask(&proxy).await),
                Some(Change::Service(false)) => tell(Mode::Unknown),
                // The proxy may still know what the one before said.
                Some(Change::Service(true)) => break,
                None => return Ok(()),
            }
        }
    }
}

async fn ask(proxy: &Proxy<'_>) -> Mode {
    match proxy.get_property::<String>("ActiveProfile").await {
        Ok(mode) if mode == "power-saver" => Mode::Saving,
        Ok(_) => Mode::Other,
        Err(error) => {
            log::debug!("can't ask for the power mode: {error}");
            Mode::Unknown
        }
    }
}

/// Whether the computer runs on its battery, or `None` if it has none.
///
/// The kernel tells it, so this needs no service, and also works in the Flatpak.
pub fn on_battery() -> Option<bool> {
    on_battery_in(Path::new("/sys/class/power_supply"))
}

fn on_battery_in(folder: &Path) -> Option<bool> {
    let read = |supply: &Path, name| {
        let words = std::fs::read_to_string(supply.join(name)).unwrap_or_default();
        words.trim().to_owned()
    };
    let supplies = std::fs::read_dir(folder).ok()?.flatten().map(|supply| supply.path());
    // Those of mice and headphones have the scope "Device".
    let batteries =
        supplies.filter(|it| read(it, "type") == "Battery" && read(it, "scope") != "Device");
    batteries.map(|it| read(&it, "status") == "Discharging").reduce(|one, other| one || other)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use futures::channel::mpsc;
    use zbus::connection::Builder;

    use super::*;

    #[test]
    fn only_the_computers_own_battery_counts() {
        let folder = tempfile::tempdir().unwrap();
        let add = |name: &str, files: &[(&str, &str)]| {
            let supply = folder.path().join(name);
            std::fs::create_dir_all(&supply).unwrap();
            for (file, words) in files {
                std::fs::write(supply.join(file), format!("{words}\n")).unwrap();
            }
        };
        assert_eq!(on_battery_in(&folder.path().join("nothing")), None);
        add("ACAD", &[("type", "Mains"), ("online", "0")]);
        add("mouse", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")]);
        assert_eq!(on_battery_in(folder.path()), None);
        add("BAT0", &[("type", "Battery"), ("status", "Not charging")]);
        assert_eq!(on_battery_in(folder.path()), Some(false));
        add("BAT1", &[("type", "Battery"), ("status", "Discharging")]);
        assert_eq!(on_battery_in(folder.path()), Some(true));
    }

    struct Service(String);

    #[zbus::interface(name = "org.freedesktop.UPower.PowerProfiles")]
    impl Service {
        #[zbus(property)]
        fn active_profile(&self) -> String {
            self.0.clone()
        }

        #[zbus(property)]
        fn set_active_profile(&mut self, mode: String) {
            self.0 = mode;
        }
    }

    #[tokio::test]
    async fn follows_the_service_while_it_comes_and_goes() {
        const NAME: &str = "org.freedesktop.UPower.PowerProfiles";
        const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("bus.conf");
        std::fs::write(&config, include_str!("../tests/app/bus.conf")).unwrap();
        let mut bus = Command::new("dbus-daemon")
            .args(["--nofork", "--print-address"])
            .arg(format!("--config-file={}", config.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is installed");
        let mut address = String::new();
        BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim();

        let connection = Builder::address(address).build().await.unwrap();
        let (sender, mut modes) = mpsc::unbounded();
        let following = tokio::spawn(async move {
            let mut last = None;
            let tell = |mode| {
                if last.replace(mode) != Some(mode) {
                    sender.unbounded_send(mode).unwrap();
                }
            };
            follow_on(&connection, tell).await
        });
        let mut next = async || {
            tokio::time::timeout(Duration::from_secs(10), modes.next()).await.unwrap().unwrap()
        };
        let start = async |mode: &str| {
            let service = Builder::address(address).name(NAME);
            service.serve_at(PATH, Service(mode.into())).build().await.unwrap()
        };
        assert_eq!(next().await, Mode::Unknown);
        let service = start("power-saver").await;
        assert_eq!(next().await, Mode::Saving);
        let proxy = Proxy::new(&service, NAME, PATH, NAME).await.unwrap();
        proxy.set_property("ActiveProfile", "balanced").await.unwrap();
        assert_eq!(next().await, Mode::Other);
        drop(proxy);
        service.close().await.unwrap();
        assert_eq!(next().await, Mode::Unknown);
        let _service = start("power-saver").await;
        assert_eq!(next().await, Mode::Saving);

        following.abort();
        bus.kill().unwrap();
        bus.wait().unwrap();
    }
}
