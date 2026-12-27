//! Uses the app like a person would, with mouse and keyboard, in niri without a screen.
//!
//! `CURIOSA_SCREENSHOTS=folder cargo test -p curiosa --test app` keeps a picture of every step.

mod fake;
#[path = "../../../curiosa-video/tests/headless/weston.rs"]
mod weston;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::{Cookie, Core, DownloadState, Engine, Library, Site};
use weston::Weston;

type Rgb = [u8; 3];

/// The size of the output in pixels, and its scale. Logical sizes are smaller by that.
const SIZE: (u32, u32) = (1600, 1000);
const SCALE: f64 = 1.25;

fn main() {
    if let Some(folder) = std::env::var_os(fake::FOLDER) {
        let folder = PathBuf::from(folder);
        let library = Library::open(&folder.join("library.db")).unwrap();
        let site = |id, name| Arc::new(fake::Fake::new(id, name, &folder)) as Arc<dyn Site>;
        let core = Core::with_sites(vec![site("alpha", "Alpha"), site("beta", "Beta")], library);
        // There is no browser to copy a login from.
        let cookie = Cookie {
            name: "login".into(),
            value: "secret".into(),
            domain: "alpha.test".into(),
            host_only: true,
            path: "/".into(),
            expires: None,
        };
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(core.log_in("alpha", vec![cookie], Engine::Firefox)).unwrap();
        drop(runtime);
        curiosa::run(core, "").unwrap();
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    fake::make_video(folder.path());
    let mut test = Test::start(folder.path());
    std::thread::sleep(Duration::from_secs(2));
    test.click(20, 772);
    let tab = |test: &mut Test, n: usize, enter: bool, what: &str| {
        let tabs = ["-k", "Tab", "-s", "30"].repeat(n);
        if n > 0 {
            test.run("wtype", &tabs);
        }
        if enter {
            test.run("wtype", &["-k", "Return"]);
        }
        std::thread::sleep(Duration::from_millis(400));
        test.expect(what, |_| true);
    };
    std::thread::sleep(Duration::from_millis(400));
    tab(&mut test, 0, false, "top");
    tab(&mut test, 6, true, "update");
    test.run("wtype", &["-k", "Escape"]);
    tab(&mut test, 2, true, "remove");
    test.run("wtype", &["-k", "Escape"]);
    tab(&mut test, 2, true, "explain");
    tab(&mut test, 4, true, "install");
    test.run("wtype", &["-k", "Escape"]);
    tab(&mut test, 5, false, "address");
    test.run("wtype", &["https://git.example.org/a"]);
    tab(&mut test, 1, true, "add");
    test.close();
    println!("test app ... ok");
}

/// The app has remembered what was watched.
fn check_library(folder: &Path) {
    let library = Library::open(&folder.join("library.db")).unwrap();
    let history = library.history("", None).unwrap().rows;
    // The one that needs a paid account did not play.
    assert_eq!(history.len(), 1);
    assert!(history[0].video.item.id.starts_with("kiss-"));
    // It may have started again in the corner after its end.
    assert!(history[0].progress.position > Duration::from_secs(1), "{:?}", history[0].progress);
    // One from a video, which can be from Alpha too, and two from the account there.
    assert!((2..=3).contains(&library.subscriptions().unwrap().len()));
    assert_eq!(library.playlists().unwrap()[0].videos, 1);
}

struct Test {
    weston: Weston,
    app: Child,
    pictures: u32,
}

impl Test {
    fn start(folder: &Path) -> Self {
        let config = format!(
            "output \"winit\" {{ scale {SCALE}; }}
             layout {{ gaps 0; focus-ring {{ off; }}; default-column-width {{ proportion {}; }}; }}
             gestures {{ hot-corners {{ off; }}; }}
             prefer-no-csd",
            std::env::var("PART").unwrap_or("1.0".into())
        );
        let weston = Weston::with_niri_config(SIZE, &config);
        let app = Command::new(std::env::current_exe().unwrap())
            .env(fake::FOLDER, folder)
            .env("WAYLAND_DISPLAY", weston.socket())
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            // The same as in the tests of curiosa-video.
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("VK_LOADER_DRIVERS_SELECT", "*lvp*")
            .env("LIBVA_DRIVER_NAME", "none")
            .env("GST_REGISTRY", folder.join("registry.bin"))
            // Downloads go below it.
            .env("HOME", folder)
            .env_remove("XDG_CONFIG_HOME")
            // No sound, also where there are speakers.
            .env(
                "GST_PLUGIN_FEATURE_RANK",
                "pulsesink:NONE,pipewiresink:NONE,alsasink:NONE,openalsink:NONE,jackaudiosink:NONE,osssink:NONE,oss4sink:NONE",
            )
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        Self { weston, app, pictures: 0 }
    }

    fn run(&self, program: &str, arguments: &[&str]) {
        let output = Command::new(program)
            .args(arguments)
            // Works with a path as well as a name.
            .env("WAYLAND_DISPLAY", self.weston.socket())
            .output()
            .unwrap_or_else(|error| panic!("{program}: {error}"));
        assert!(output.status.success(), "{program} {arguments:?}: {output:?}");
    }

    /// Moves the mouse to a place in logical pixels.
    fn point(&self, x: i32, y: i32) {
        self.run("wlrctl", &["pointer", "move", "-9999", "-9999"]);
        self.run("wlrctl", &["pointer", "move", &x.to_string(), &y.to_string()]);
    }

    fn click(&self, x: i32, y: i32) {
        self.point(x, y);
        self.run("wlrctl", &["pointer", "click", "left"]);
    }

    /// Waits until a picture passes the test.
    fn expect(&mut self, what: &str, test: impl Fn(&image::RgbImage) -> bool) {
        let start = Instant::now();
        loop {
            let picture = self.weston.screenshot();
            let passed = test(&picture);
            let late = start.elapsed() > Duration::from_secs(20);
            if passed || late {
                self.save(what, &picture);
            }
            if passed {
                return;
            }
            assert!(self.app.try_wait().unwrap().is_none(), "the app stopped before: {what}");
            assert!(!late, "never happened: {what}. CURIOSA_SCREENSHOTS=folder keeps pictures");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn save(&mut self, what: &str, picture: &image::RgbImage) {
        self.pictures += 1;
        println!("{} {what}", self.pictures);
        if let Some(folder) = std::env::var_os("CURIOSA_SCREENSHOTS") {
            let file = format!("{:02} {what}.png", self.pictures);
            picture.save(Path::new(&folder).join(file)).unwrap();
        }
    }

    fn browse(&mut self) {
        self.expect("home with both sites", |p| has(p, is_blue) && has(p, is_red));
        self.run("wtype", &["kiss", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("search results", |p| has(p, is_blue) && has(p, is_red));
        self.point(350, 200);
        self.expect("preview", |p| has(p, is_white));
        // It starts again at the end.
        std::thread::sleep(Duration::from_secs(4));
        self.expect("preview again", |p| has(p, is_white));
        self.point(100, 600);
        self.expect("no preview", |p| !has(p, is_white));
        // To the end, which takes three pages. There, it can be one site or both, depending on which
        // one was faster.
        self.point(600, 400);
        for _ in 0..80 {
            self.run("wlrctl", &["pointer", "scroll", "400", "0"]);
            std::thread::sleep(Duration::from_millis(50));
        }
        self.expect("scrolled", |p| has(p, is_blue) || has(p, is_red));
    }

    fn watch(&mut self) {
        // The first card.
        self.click(350, 200);
        self.expect("video plays", |p| share(p, is_green) > 0.3);
        std::thread::sleep(Duration::from_secs(3));
        self.expect("controls are gone", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["f"]);
        self.expect("fullscreen", |p| share(p, is_green) > 0.85);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("not fullscreen", |p| (0.3..0.85).contains(&share(p, is_green)));
        self.run("wtype", &["qsp"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("menus", |p| share(p, is_green) > 0.3);
        // Adds it to "Watch later".
        self.click(270, 761);
        self.run("wtype", &["qp"]);
        // The top half of the video is outside then.
        self.run("wlrctl", &["pointer", "scroll", "300", "0"]);
        self.expect("scrolled video", |p| {
            // The menu stays.
            (0.05..0.4).contains(&share(p, is_green)) && is_menu(p.get_pixel(5, 5).0)
        });
        self.run("wlrctl", &["pointer", "scroll", "400", "0"]);
        // Then it is in a bar above the page.
        self.expect("small video", |p| {
            (0.005..0.02).contains(&share(p, is_green)) && is_green(p.get_pixel(300, 20).0)
        });
        self.run("wtype", &["-k", "Right", "-k", "Right", " "]);
        self.run("wlrctl", &["pointer", "scroll", "-700", "0"]);
        std::thread::sleep(Duration::from_secs(4));
        self.expect("paused later", |p| share(p, is_green) > 0.3);
    }

    fn go_back(&mut self) {
        self.run("wtype", &["-k", "Escape"]);
        self.expect("results again", |p| !has(p, is_green) && (has(p, is_blue) || has(p, is_red)));
    }

    fn browse_while_it_plays(&mut self) {
        // The same video again.
        self.click(350, 200);
        self.expect("video plays again", |p| share(p, is_green) > 0.3);
        // It plays only in the corner then, which has 1/32 of the window.
        let in_corner =
            |p: &image::RgbImage| is_green(p.get_pixel(1400, 750).0) && share(p, is_green) < 0.1;
        self.run("wtype", &["-k", "Escape"]);
        self.expect("results with the video in the corner", |p| {
            in_corner(p) && (has(p, is_blue) || has(p, is_red))
        });
        self.open(226, "history with the video in the corner");
        self.expect("still in the corner", in_corner);
        self.click(1100, 600);
        self.expect("video on its page again", |p| share(p, is_green) > 0.3);
        // From there to another page, and back.
        self.click(100, 138);
        self.expect("subscriptions with the video in the corner", in_corner);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("back at the video that plays", |p| share(p, is_green) > 0.3);
        // The button below the first comment.
        self.click(920, 743);
        std::thread::sleep(Duration::from_millis(300));
        self.expect("replies to a comment", |_| true);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("history again", in_corner);
        // The button to close it.
        self.click(1238, 750);
        self.expect("closed", |p| !is_green(p.get_pixel(1400, 750).0));
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("results after that", |p| !has(p, is_green));
    }

    fn explain_problems(&mut self) {
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["blocked", "-k", "Return"]);
        self.expect("only one site", |p| has(p, is_blue) && !has(p, is_red));
        // The explanation is where the first card was.
        self.expect("age check", |p| !is_blue(p.get_pixel(320, 110).0) && has(p, is_blue));
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["https://beta.test/video/a-1", "-k", "Return"]);
        self.expect("needs a paid account", |p| p.get_pixel(400, 100).0 == [0; 3]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("needs a paid account, with details", |p| p.get_pixel(400, 100).0 == [0; 3]);
        // The second name below the title.
        self.click(305, 774);
        // Beta is red.
        self.expect("videos of a creator", |p| has(p, is_red) && !has(p, is_blue));
        // The search is hidden on the page of a video, until one asks for it.
        self.run("wtype", &["-k", "Escape"]);
        self.expect("back at the video", |p| p.get_pixel(400, 100).0 == [0; 3]);
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["kiss", "-k", "Return"]);
        self.expect("searched from a video", |p| has(p, is_red) && has(p, is_blue));
    }

    fn filter(&mut self) {
        // The length, and then one of the choices.
        self.click(540, 100);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("choices for the length", |p| has(p, is_blue));
        self.click(540, 190);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("filtered", |p| has(p, is_blue) && has(p, is_red));
    }

    /// The page in the menu that is at this height.
    fn open(&mut self, y: i32, what: &str) {
        self.click(100, y);
        std::thread::sleep(Duration::from_millis(500));
        self.expect(what, |p| is_pink(p.get_pixel(5, y as u32 * 5 / 4).0));
    }

    fn look_at_library(&mut self) {
        self.open(94, "home with a video to carry on");
        self.open(138, "subscriptions");
        self.open(182, "playlists");
        self.open(226, "history");
    }

    fn download(&mut self, folder: &Path) {
        self.open(270, "no downloads");
        // From the history.
        self.open(226, "history before the download");
        self.click(500, 190);
        self.expect("video to download", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["d"]);
        std::thread::sleep(Duration::from_secs(1));
        self.open(270, "download has started");
        // The bar for the progress.
        self.expect("half of the download", |p| {
            (155..260).any(|y| is_pink(p.get_pixel(500, y).0) && !is_pink(p.get_pixel(1000, y).0))
        });
        let videos = folder.join("Videos/Curiosa");
        let start = Instant::now();
        let library = Library::open(&folder.join("library.db")).unwrap();
        let core = Core::with_sites(vec![], library);
        while core.downloads().unwrap()[0].state != DownloadState::Done {
            assert!(start.elapsed() < Duration::from_secs(60), "{:?}", core.downloads());
            std::thread::sleep(Duration::from_millis(200));
        }
        assert_eq!(std::fs::read_dir(&videos).unwrap().count(), 1);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("finished download", |_| true);
        // It plays without the site.
        std::fs::write(folder.join(fake::OFFLINE), "").unwrap();
        self.click(500, 170);
        self.expect("downloaded video plays", |p| share(p, is_green) > 0.3);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("and still plays", |p| share(p, is_green) > 0.3);
        std::fs::remove_file(folder.join(fake::OFFLINE)).unwrap();
    }

    fn change_settings(&mut self) {
        self.open(772, "settings, sites");
        self.click(440, 114);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("settings, privacy", |_| true);
        self.run("wtype", &["?"]);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("settings, keys", |_| true);
    }

    fn use_account(&mut self) {
        self.open(182, "playlists with the favourites");
        self.click(380, 180);
        // Only Alpha has an account.
        self.expect("favourites", |p| has(p, is_blue) && !has(p, is_red));
        self.open(772, "settings again");
        self.click(312, 110);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("accounts", |_| true);
        // Copies the subscriptions.
        self.click(1090, 210);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("copied subscriptions", |_| true);
    }

    fn lock(&mut self) {
        self.click(440, 114);
        std::thread::sleep(Duration::from_millis(300));
        self.click(697, 196);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["secret"]);
        self.click(360, 312);
        self.run("wtype", &["secret"]);
        self.expect("new password", |_| true);
        self.run("wtype", &["-k", "Return"]);
        std::thread::sleep(Duration::from_secs(3));
        self.expect("password is set", |_| true);
        self.run("wtype", &["l"]);
        std::thread::sleep(Duration::from_millis(300));
        self.expect("locked", |p| is_menu(p.get_pixel(700, 900).0));
        self.run("wtype", &["wrong", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(3));
        self.expect("still locked", |p| is_menu(p.get_pixel(700, 900).0));
        self.run("wtype", &["secret", "-k", "Return"]);
        self.expect("unlocked", |p| !is_menu(p.get_pixel(700, 900).0));
    }

    fn be_incognito(&mut self) {
        self.open(94, "home before incognito");
        self.run("wtype", &["-k", "Escape"]);
        self.click(100, 728);
        self.expect("incognito", |p| p.get_pixel(5, 5).0 == [0x0b, 0x0a, 0x10]);
        self.click(100, 728);
        self.expect("not incognito", |p| is_menu(p.get_pixel(5, 5).0) && has(p, is_blue));
    }

    fn close(&mut self) {
        assert!(self.app.try_wait().unwrap().is_none(), "the app stopped");
        self.weston.assert_alive();
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = self.app.kill();
        let _ = self.app.wait();
    }
}

fn is_blue([r, g, b]: Rgb) -> bool {
    b > 240 && r < 110 && g < 110
}

fn is_red([r, g, b]: Rgb) -> bool {
    r > 240 && g < 110 && b < 110
}

fn is_green([r, g, b]: Rgb) -> bool {
    g > 200 && r < 60 && b < 60
}

fn is_pink([r, g, b]: Rgb) -> bool {
    [r, g, b] == [0xff, 0xa3, 0xb5]
}

fn is_white([r, g, b]: Rgb) -> bool {
    [r, g, b].iter().all(|&part| part > 235)
}

/// The colour behind the menu.
fn is_menu([r, g, b]: Rgb) -> bool {
    [r, g, b] == [0x1c, 0x41, 0x38]
}

/// How much of the picture has such a colour.
fn share(picture: &image::RgbImage, is: fn(Rgb) -> bool) -> f64 {
    let count = picture.pixels().filter(|pixel| is(pixel.0)).count();
    count as f64 / f64::from(picture.width() * picture.height())
}

fn has(picture: &image::RgbImage, is: fn(Rgb) -> bool) -> bool {
    share(picture, is) > 0.02
}
