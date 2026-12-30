//! Starts a compositor without a screen. Also used by the unit tests.

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Weston {
    process: Child,
    niri: Option<Child>,
    folder: tempfile::TempDir,
}

impl Weston {
    /// The size of its only output.
    pub const SIZE: (u32, u32) = (800, 600);

    /// Every window fills the output, but Weston 16.0.0 crashes if there is more than one.
    #[allow(dead_code, reason = "the unit tests have no window")]
    pub fn fullscreen() -> Self {
        Self::start("kiosk", false, Self::SIZE)
    }

    /// The same, for an SDR screen, but it understands the colours of HDR windows.
    #[allow(dead_code, reason = "the unit tests need no colours")]
    pub fn with_colour_management() -> Self {
        Self::start("kiosk", true, Self::SIZE)
    }

    /// Niri, as the only window. Every window in it fills the output.
    #[allow(dead_code, reason = "the unit tests have no window")]
    pub fn with_niri() -> Self {
        let config = "cursor { hide-after-inactive-ms 1; }\nwindow-rule { open-fullscreen true; }";
        Self::with_niri_config(Self::SIZE, config)
    }

    /// Niri with an output of this size, and with these settings.
    #[allow(dead_code, reason = "the unit tests have no window")]
    pub fn with_niri_config(size: (u32, u32), config: &str) -> Self {
        let settings =
            format!("hotkey-overlay {{ skip-at-startup; }}\nanimations {{ off; }}\n{config}\n");
        let mut weston = Self::start("kiosk", false, size);
        let config = weston.folder.path().join("niri.kdl");
        std::fs::write(&config, settings).unwrap();
        let log = std::fs::File::create(weston.folder.path().join("niri.log")).unwrap();
        let niri = Command::new("niri")
            .arg(format!("--config={}", config.display()))
            .env("XDG_RUNTIME_DIR", weston.folder.path())
            .env("WAYLAND_DISPLAY", "wayland-test")
            .env_remove("DISPLAY")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("niri is installed");
        weston.niri = Some(niri);
        let start = Instant::now();
        while !weston.socket().exists() {
            let log = std::fs::read_to_string(weston.folder.path().join("niri.log"));
            assert!(start.elapsed() < Duration::from_secs(20), "{}", log.unwrap());
            std::thread::sleep(Duration::from_millis(20));
        }
        weston
    }

    /// Windows are in random places.
    #[allow(dead_code, reason = "the tests of the app need niri")]
    pub fn desktop() -> Self {
        Self::start("desktop", false, Self::SIZE)
    }

    fn start(shell: &str, colour_management: bool, size: (u32, u32)) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("weston.ini");
        let settings = format!(
            // Magenta behind everything, so that holes are easy to see.
            "[core]\ncolor-management={colour_management}\n[shell]\nbackground-color=0xffff00ff\n"
        );
        std::fs::write(&config, settings).unwrap();
        let log = std::fs::File::create(folder.path().join("weston.log")).unwrap();
        let process = Command::new("weston")
            .args(["--backend=headless", "--renderer=gl"])
            .arg(format!("--config={}", config.display()))
            .args(["--socket=wayland-test", "--idle-time=0", "--debug"])
            .arg(format!("--shell={shell}"))
            .arg(format!("--width={}", size.0))
            .arg(format!("--height={}", size.1))
            .env("XDG_RUNTIME_DIR", folder.path())
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("weston is installed");
        let weston = Self { process, niri: None, folder };
        let start = Instant::now();
        while !weston.folder.path().join("wayland-test").exists() {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", weston.log());
            std::thread::sleep(Duration::from_millis(20));
        }
        weston
    }

    /// Fails if the app crashed the compositor.
    #[allow(dead_code, reason = "the unit tests notice it anyway")]
    pub fn assert_alive(&mut self) {
        if let Some(status) = self.process.try_wait().unwrap() {
            panic!("weston stopped: {status}\n{}", self.log());
        }
    }

    pub fn uses_niri(&self) -> bool {
        self.niri.is_some()
    }

    pub fn socket(&self) -> std::path::PathBuf {
        // Niri takes the first number that is free.
        let name = if self.uses_niri() { "wayland-1" } else { "wayland-test" };
        self.folder.path().join(name)
    }

    pub fn log(&self) -> String {
        let log = std::fs::read_to_string(self.folder.path().join("weston.log"));
        // Leaves out the long list of features at the start.
        let is_event = |line: &&str| !line.starts_with(' ') && !line.is_empty();
        log.unwrap_or_default().lines().filter(is_event).collect::<Vec<_>>().join("\n")
    }

    pub fn kill(&mut self) {
        if let Some(niri) = &mut self.niri {
            let _ = niri.kill();
            let _ = niri.wait();
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }

    /// Takes a picture of the whole output.
    #[allow(dead_code, reason = "the unit tests take none")]
    pub fn screenshot(&self) -> image::RgbImage {
        for file in std::fs::read_dir(self.folder.path()).unwrap().flatten() {
            if file.path().extension().is_some_and(|extension| extension == "png") {
                std::fs::remove_file(file.path()).unwrap();
            }
        }
        let output = Command::new("weston-screenshooter")
            .current_dir(self.folder.path())
            .env("XDG_RUNTIME_DIR", self.folder.path())
            .env("WAYLAND_DISPLAY", "wayland-test")
            .output()
            .expect("weston-screenshooter is installed");
        let picture = std::fs::read_dir(self.folder.path())
            .unwrap()
            .flatten()
            .map(|file| file.path())
            .find(|path| path.extension().is_some_and(|extension| extension == "png"))
            .unwrap_or_else(|| panic!("no screenshot: {output:?}\n{}", self.log()));
        image::open(picture).unwrap().to_rgb8()
    }
}

impl Drop for Weston {
    fn drop(&mut self) {
        self.kill();
    }
}
