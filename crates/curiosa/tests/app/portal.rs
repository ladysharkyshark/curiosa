//! The part of a desktop that shows the dialogs for files. This one shows nothing, and answers at once.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use zbus::connection::Builder;
use zbus::{Connection, ObjectPath, OwnedObjectPath, Variant};

/// What the dialogs were asked for, and what someone chooses in the next one.
#[derive(Default)]
struct Dialogs {
    asked: Vec<String>,
    choice: Option<PathBuf>,
}

/// Not the one of the computer, which not every computer has.
const BUS: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

pub struct Portal {
    bus: Child,
    pub address: String,
    dialogs: Arc<Mutex<Dialogs>>,
    // Answers as long as it is open.
    _connection: Connection,
}

impl Portal {
    /// Keeps the settings of its bus in this folder.
    pub fn start(folder: &Path) -> Self {
        let config = folder.join("bus.conf");
        std::fs::write(&config, BUS).unwrap();
        let mut bus = Command::new("dbus-daemon")
            .args(["--nofork", "--print-address"])
            .arg(format!("--config-file={}", config.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is installed");
        let mut address = String::new();
        BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        let dialogs = Arc::<Mutex<Dialogs>>::default();
        let connection = Builder::address(address.as_str())
            .name("org.freedesktop.portal.Desktop")
            .serve_at("/org/freedesktop/portal/desktop", FileChooser(dialogs.clone()))
            .build();
        let connection = zbus::block_on(connection).unwrap();
        Self { bus, address, dialogs, _connection: connection }
    }

    /// Chooses this file in every dialog from now on, or closes them without a choice.
    pub fn choose(&self, file: Option<PathBuf>) {
        self.dialogs.lock().unwrap().choice = file;
    }

    /// The dialogs so far: what they are for, and the name that they suggest.
    pub fn asked(&self) -> Vec<String> {
        self.dialogs.lock().unwrap().asked.clone()
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        let _ = self.bus.kill();
        let _ = self.bus.wait();
    }
}

struct FileChooser(Arc<Mutex<Dialogs>>);

type Options<'a> = HashMap<&'a str, Variant<'a>>;

impl FileChooser {
    async fn answer(
        &self,
        what: &str,
        options: &Options<'_>,
        sender: Option<&str>,
        connection: &Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let word = |name| match options.get(name) {
            Some(Variant::Str(word)) => word.as_str(),
            _ => "",
        };
        let choice = {
            let mut dialogs = self.0.lock().unwrap();
            dialogs.asked.push(format!("{what} {}", word("current_name")).trim().to_owned());
            dialogs.choice.clone()
        };
        let sender = sender.unwrap_or_default().trim_start_matches(':').replace('.', "_");
        let token = word("handle_token");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let path = ObjectPath::try_from(path).unwrap();
        let uris: Vec<_> = choice.iter().map(|file| format!("file://{}", file.display())).collect();
        // 1 means that someone closed the dialog.
        let response = u32::from(uris.is_empty());
        let results = HashMap::from([("uris", Variant::from(uris))]);
        let interface = "org.freedesktop.portal.Request";
        connection
            .emit_signal(None::<&str>, &path, interface, "Response", &(response, results))
            .await?;
        Ok(path.into())
    }
}

#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl FileChooser {
    async fn open_file(
        &self,
        _parent: &str,
        _title: &str,
        options: Options<'_>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let sender = header.sender().map(|name| name.as_str());
        self.answer("open", &options, sender, connection).await
    }

    async fn save_file(
        &self,
        _parent: &str,
        _title: &str,
        options: Options<'_>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let sender = header.sender().map(|name| name.as_str());
        self.answer("save", &options, sender, connection).await
    }
}
