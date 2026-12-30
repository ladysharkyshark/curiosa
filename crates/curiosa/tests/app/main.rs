//! Uses the app like a person would, with mouse and keyboard, in niri without a screen.
//!
//! `CURIOSA_SCREENSHOTS=folder cargo test -p curiosa --test app` keeps a picture of every step.

#[path = "../../../curiosa-core/tests/common/mod.rs"]
mod build;
mod fake;
mod portal;
#[allow(dead_code, reason = "this test needs only a part of it")]
#[path = "../../../curiosa-core/tests/common/repo.rs"]
mod repo;
#[path = "../../../curiosa-video/tests/headless/weston.rs"]
mod weston;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use build::build;
use curiosa_core::types::{CreatorItem, HomeSection, Niche, VideoItem};
use curiosa_core::{
    Cookie, Core, DownloadState, Engine, InstalledPlugin, Library, PlaylistId, Plugins,
    SettingValue, Share, SiteCreator, SiteNiche, SiteVideo,
};
use curiosa_video::ColorSupport;
use weston::Weston;

type Rgb = [u8; 3];

/// The size of the output in pixels, and its scale. Logical sizes are smaller by that.
const SIZE: (u32, u32) = (1600, 1000);
const SCALE: f64 = 1.25;

/// The switch of Beta and the button on the first page, in logical pixels.
const BETA: (i32, i32) = (880, 500);
const GO_ON: (i32, i32) = (446, 610);

fn main() {
    if let Some(folder) = std::env::var_os(fake::FOLDER) {
        let folder = PathBuf::from(folder);
        // There is no browser to copy a login from.
        let cookie = Cookie {
            name: "login".into(),
            value: "secret".into(),
            domain: "alpha.test".into(),
            host_only: true,
            path: "/".into(),
            expires: None,
        };
        let runtime = runtime();
        let core = runtime.block_on(fake::core(&folder));
        runtime.block_on(core.log_in("alpha", vec![cookie], Engine::Firefox)).unwrap();
        drop(runtime);
        // As on a desktop with the wrong colors, and a GPU that could correct them.
        let colors = || Some(ColorSupport::Convertible);
        curiosa::run_with(core, "", colors).unwrap();
        return;
    }
    back_up();
    if std::env::args().any(|argument| argument == "backup") {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    fake::make_video(folder.path());
    let mut test = Test::start(folder.path(), None);
    test.welcome(folder.path());
    test.browse(folder.path());
    test.watch();
    test.go_back();
    test.browse_while_it_plays();
    test.explain_problems();
    test.filter();
    test.hide_ai();
    test.watch_shorts();
    test.follow_niches();
    test.look_at_library();
    test.download(folder.path());
    test.change_settings(folder.path());
    test.manage_plugins(folder.path());
    test.use_account(folder.path());
    test.set_up_site(folder.path());
    test.lock();
    test.tell_the_site(folder.path());
    test.be_incognito();
    test.close();
    check_library(folder.path());
    println!("test app ... ok");
}

/// Import and export, in an app that nobody has used yet. The first file is from another device.
fn back_up() {
    let folder = tempfile::tempdir().unwrap();
    let export = other_library().export().unwrap();
    let from_elsewhere = folder.path().join("from elsewhere.json");
    std::fs::write(&from_elsewhere, &export).unwrap();
    let portal = portal::Portal::start(folder.path());
    let mut test = Test::start(folder.path(), Some(&portal.address));
    test.expect("welcome", is_welcome);
    // The button is the last but one.
    test.tab(-2);
    test.run("wtype", &["-k", "Return"]);
    test.expect("new app", |p| has(p, is_blue));
    let now = || Library::open(&folder.path().join("library.db")).unwrap().export().unwrap();
    let nothing = now();
    test.open(772, "settings of a new app");
    test.click(330, 114);
    std::thread::sleep(Duration::from_millis(500));

    // Someone who closes the dialogs changes nothing.
    portal.choose(None);
    test.click(1219, 198);
    test.wait_until("dialog to export", || portal.asked().len() == 1);
    test.click(1218, 277);
    test.wait_until("dialog to import", || portal.asked().len() == 2);
    let [save, open] = &portal.asked()[..] else { unreachable!() };
    assert!(save.starts_with("save curiosa-20") && save.ends_with(".json"), "{save}");
    assert_eq!(open, "open");
    assert_eq!(now(), nothing);

    portal.choose(Some(from_elsewhere));
    test.click(1218, 277);
    test.wait_until("import", || now() == export);
    std::thread::sleep(Duration::from_millis(500));
    test.expect("imported", |_| true);

    let backup = folder.path().join("backup.json");
    portal.choose(Some(backup.clone()));
    test.click(1219, 198);
    test.wait_until("export", || std::fs::read_to_string(&backup).is_ok_and(|file| file == export));
    // Only for this user, because it says what they watch.
    let mode = std::fs::metadata(&backup).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    std::thread::sleep(Duration::from_millis(500));
    test.expect("exported", |_| true);
    test.close();
}

/// A library with something of everything that an export has.
fn other_library() -> Library {
    let creator =
        CreatorItem { id: "ann".into(), name: "Ann Ünal".into(), avatar: None, ai: false };
    let video = |id: &str| {
        let item = VideoItem {
            id: id.into(),
            title: format!("A “quoted” title 🌷 of {id}"),
            thumbnail: Some(format!("https://alpha.test/{id}.png")),
            preview: None,
            animation: None,
            watched: None,
            duration: Some(20),
            height: Some(1080),
            views: None,
            rating: None,
            uploaded: Some(1_700_000_000),
            creator: Some(creator.clone()),
            ai: false,
        };
        SiteVideo { site: "alpha".into(), item }
    };
    let (site, length) = ("alpha", Some(Duration::from_secs(20)));
    let library = Library::in_memory().unwrap();
    library.open_video(&video("started")).unwrap();
    library.watched_to(site, "started", Duration::from_secs(9), length).unwrap();
    library.open_video(&video("watched")).unwrap();
    library.watched_to(site, "watched", Duration::from_secs(20), length).unwrap();
    library.watched_short(&video("short"), length).unwrap();
    library.subscribe(&SiteCreator { site: site.into(), item: creator.clone() }).unwrap();
    let (id, name) = ("trains".into(), "Slow trains".into());
    let (description, picture, members, videos) = (None, None, None, None);
    let item = Niche { id, name, description, picture, members, videos };
    library.follow_niche(&SiteNiche { site: site.into(), item }).unwrap();
    let evening = library.create_playlist("Evening").unwrap();
    library.add_to_playlist(evening, &video("second")).unwrap();
    library.add_to_playlist(evening, &video("first")).unwrap();
    library.add_to_playlist(PlaylistId::WATCH_LATER, &video("later")).unwrap();
    library.mark_ai(&video("started"), true).unwrap();
    library
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap()
}

/// What the app knows about plugins, read from its files as at a new start.
fn plugins_now(folder: &Path) -> Plugins {
    runtime().block_on(fake::core(folder)).plugins().unwrap()
}

/// The plugin from the repo.
fn lantern(plugins: &Plugins) -> Option<&InstalledPlugin> {
    plugins.installed.iter().find(|plugin| plugin.id == "lantern")
}

/// The app has remembered what was watched.
fn check_library(folder: &Path) {
    let library = Library::open(&folder.join("library.db")).unwrap();
    let history = library.history("", None).unwrap().rows;
    // The one that needs a paid account did not play.
    let [last, history @ ..] = &history[..] else { panic!("the history is empty") };
    assert_eq!((last.video.site.as_str(), history.len()), ("gamma", 2));
    assert!(history.iter().all(|watched| watched.video.item.id.starts_with("kiss-")));
    // It may have started again in the corner after its end.
    assert!(history[0].progress.position > Duration::from_secs(1), "{:?}", history[0].progress);
    // One from a video, which can be from Alpha too, and two from the account there.
    assert!((2..=3).contains(&library.subscriptions().unwrap().len()));
    assert_eq!(library.playlists().unwrap()[0].videos, 1);
    // The other one was not watched to its end.
    let shorts = library.shorts_history("", None).unwrap().rows;
    let shorts: Vec<_> = shorts.iter().map(|short| short.video.item.id.as_str()).collect();
    assert_eq!(shorts, ["short-0"]);
    let niches = library.followed_niches().unwrap();
    let niches: Vec<_> = niches.iter().map(|niche| niche.item.id.as_str()).collect();
    assert_eq!(niches, ["lighthouses", "slow trains"]);
    assert_eq!(library.settings().home, HomeSection::Newest);
}

struct Test {
    weston: Weston,
    app: Child,
    pictures: u32,
}

impl Test {
    /// Starts the app. Its dialogs come from the bus with this address.
    fn start(folder: &Path, bus: Option<&str>) -> Self {
        let config = format!(
            "output \"winit\" {{ scale {SCALE}; }}
             layout {{ gaps 0; focus-ring {{ off; }}; default-column-width {{ proportion 1.0; }}; }}
             gestures {{ hot-corners {{ off; }}; }}
             prefer-no-csd"
        );
        let weston = Weston::with_niri_config(SIZE, &config);
        let app = Command::new(std::env::current_exe().unwrap())
            .env(fake::FOLDER, folder)
            .env("CURIOSA_LICENSES", made_up_licenses(folder))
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
            .env("DBUS_SESSION_BUS_ADDRESS", bus.unwrap_or("unix:path=/nowhere"))
            // The power mode of the computer changes nothing here.
            .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nowhere")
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

    /// Nothing comes from the sites before someone goes on.
    fn welcome(&mut self, folder: &Path) {
        let settings = || Library::open(&folder.join("library.db")).unwrap().settings();
        self.expect("welcome", is_welcome);
        // These keys do something on all other pages.
        self.run("wtype", &["r/i?", "-k", "Escape"]);
        std::thread::sleep(Duration::from_secs(2));
        self.expect("still the welcome", is_welcome);
        self.click(BETA.0, BETA.1);
        self.wait_until("Beta is off", || settings().sites_off == ["beta"]);
        self.expect("a site that is off", |p| {
            // The left end of its switch.
            is_welcome(p) && !is_pink(p.get_pixel(1080, 625).0)
        });
        self.click(BETA.0, BETA.1);
        self.wait_until("Beta is on", || settings().sites_off.is_empty());
        assert!(settings().wants_welcome());
        self.click(GO_ON.0, GO_ON.1);
        self.wait_until("welcome is over", || !settings().wants_welcome());
    }

    fn browse(&mut self, folder: &Path) {
        // Beta has no recommendations without a login.
        self.expect("recommended", |p| has(p, is_blue) && !has(p, is_red));
        self.click(461, 94);
        self.expect("popular", |p| has(p, is_blue) && has(p, is_red));
        self.click(310, 94);
        self.expect("recommended again", |p| has(p, is_blue) && !has(p, is_red));
        self.click(1220, 162);
        self.expect("where to log in", |p| !has(p, is_blue) && is_pink(p.get_pixel(5, 965).0));
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(300));
        // Without Alpha, no site has any.
        self.press(6);
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["r"]);
        self.expect("no recommendations", |p| {
            is_pink(p.get_pixel(5, 120).0) && !has(p, is_blue) && is_pink(p.get_pixel(295, 340).0)
        });
        self.open(772, "settings to turn a site on");
        self.press(6);
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(300));
        self.click(559, 94);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("new", |p| has(p, is_blue) && has(p, is_red));
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["kiss", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("search results", |p| has(p, is_blue) && has(p, is_red));
        // The site says that the third one was watched.
        self.expect("check mark from the site", |p| {
            (1538..1568).any(|x| (178..200).any(|y| is_pink(p.get_pixel(x, y).0)))
        });
        // Each site is only asked again if someone wants that.
        self.run("wtype", &["/kiss", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("same results", |p| has(p, is_blue) && has(p, is_red));
        assert_eq!(fake::asked(folder, "kiss"), 2);
        self.run("wtype", &["r"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("results loaded again", |p| has(p, is_blue) && has(p, is_red));
        assert_eq!(fake::asked(folder, "kiss"), 4);
        self.point(350, 200);
        self.expect("preview", |p| has(p, is_white));
        // It starts again at the end.
        std::thread::sleep(Duration::from_secs(4));
        self.expect("preview again", |p| has(p, is_white));
        self.point(100, 600);
        self.expect("no preview", |p| !has(p, is_white));
        self.point(650, 200);
        // Its green frame.
        self.expect("animated preview", |p| has(p, is_green));
        self.expect("next frame", |p| !has(p, is_green));
        self.expect("animated preview again", |p| has(p, is_green));
        self.point(100, 600);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("no animated preview", |p| !has(p, is_green));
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
        self.open(270, "history with the video in the corner");
        self.expect("still in the corner", in_corner);
        self.click(1100, 600);
        self.expect("video on its page again", |p| share(p, is_green) > 0.3);
        // From there to another page, and back.
        self.click(100, 182);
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

    fn hide_ai(&mut self) {
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["robots", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("search with hidden AI videos", |p| has(p, is_blue) && has(p, is_red));
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["https://alpha.test/video/ai-4", "-k", "Return"]);
        // The button to watch it is where the video would be.
        let asks = |p: &image::RgbImage| {
            (100..500).any(|y| is_pink(p.get_pixel(925, y).0)) && !has(p, is_green)
        };
        std::thread::sleep(Duration::from_secs(1));
        self.expect("AI video doesn't play", asks);
        self.click(742, 346);
        self.expect("AI video plays anyway", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("search with hidden AI videos again", |p| has(p, is_blue));
        // "Show them", after which nothing says that some are hidden.
        self.click(421, 215);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("search with AI videos", |p| !is_pink(p.get_pixel(484, 268).0));
        // The video still plays in the corner.
        self.click(1238, 750);
    }

    fn watch_shorts(&mut self) {
        self.click(100, 138);
        // The site's list has the streams of this one, which is white.
        self.expect("a short plays", |p| share(p, is_white) > 0.06);
        // It is only 2 seconds long.
        std::thread::sleep(Duration::from_secs(5));
        self.expect("the short plays again", |p| share(p, is_white) > 0.06);
        // This is only the page for shorts, and not the video in the corner.
        self.run("wtype", &["-k", "Down"]);
        self.expect("next short", |p| share(p, is_green) > 0.06);
        self.point(700, 300);
        self.run("wlrctl", &["pointer", "scroll", "-100", "0"]);
        self.expect("back to the first one", |p| share(p, is_white) > 0.06);
        self.run("wtype", &["-k", "Down", "f"]);
        self.expect("short in fullscreen", |p| share(p, is_green) > 0.4);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("not in fullscreen any more", |p| share(p, is_green) < 0.4);
    }

    fn follow_niches(&mut self) {
        // The button in the invitation beside the short. The one to subscribe is only pink if the first video,
        // which can be from either site, wasn't from Alpha.
        let invites = |p: &image::RgbImage| {
            (1030..1118).any(|x| (268..288).any(|y| is_pink(p.get_pixel(x, y).0)))
        };
        self.expect("an invitation to follow niches", invites);
        self.click(859, 222);
        let results = |p: &image::RgbImage| {
            [217, 331].map(|y| is_blue(p.get_pixel(331, y).0) || is_blue(p.get_pixel(360, y).0))
        };
        self.expect("all niches", |p| results(p) == [true, true]);
        self.run("wtype", &["slow", "-k", "Return"]);
        self.expect("the niches that fit", |p| results(p) == [true, false]);
        self.click(350, 170);
        let button = |p: &image::RgbImage| is_pink(p.get_pixel(485, 175).0);
        self.expect("a niche", |p| button(p) && share(p, is_blue) > 0.2);
        self.run("wtype", &["s"]);
        self.expect("the niche is followed", |p| !button(p));
        self.run("wtype", &["-k", "Escape"]);
        self.expect("the niches that fit again", |p| results(p) == [true, false]);
        self.run("wtype", &["-k", "Escape"]);
        self.expect("no invitation any more", |p| share(p, is_green) > 0.06 && !invites(p));

        // The names below the title open a list with buttons.
        self.click(855, 341);
        std::thread::sleep(Duration::from_millis(500));
        self.click(1085, 342);
        std::thread::sleep(Duration::from_millis(500));
        // "Following" is longer to the left than "Follow".
        self.expect("a niche of the short is followed", |p| {
            (1300..1328).any(|x| (412..438).any(|y| is_pink(p.get_pixel(x, y).0)))
        });
    }

    /// The page in the menu that is at this height.
    fn open(&mut self, y: i32, what: &str) {
        self.click(100, y);
        std::thread::sleep(Duration::from_millis(500));
        self.expect(what, |p| is_pink(p.get_pixel(5, y as u32 * 5 / 4).0));
    }

    fn look_at_library(&mut self) {
        self.open(94, "home with a video to carry on");
        self.open(182, "subscriptions");
        self.open(226, "playlists");
        self.open(270, "history");
        let is_marked = |p: &image::RgbImage| {
            (440..465).any(|x| (226..426).any(|y| is_pink(p.get_pixel(x, y).0)))
        };
        self.expect("history without a check mark", |p| !is_marked(p));
        self.click(395, 100);
        self.expect("history of shorts", is_marked);
        self.click(300, 100);
        self.expect("history of other videos", |p| !is_marked(p));
        // To its end. Above it is a line that says that the AI video is hidden.
        self.click(500, 317);
        self.expect("video to watch", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["-k", "Right", "-k", "Right", "-k", "Right"]);
        self.run("wtype", &["-k", "Right", "-k", "Right", "-k", "Right"]);
        std::thread::sleep(Duration::from_secs(2));
        self.run("wtype", &["-k", "Escape"]);
        self.expect("history with a check mark", is_marked);
        // One on a card, also while its preview plays.
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["kiss", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(2));
        let is_marked = |p: &image::RgbImage| {
            (666..696).any(|x| (178..200).any(|y| is_pink(p.get_pixel(x, y).0)))
        };
        self.expect("results without a check mark", |p| has(p, is_red) && !is_marked(p));
        self.click(350, 200);
        self.expect("video from the results", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["-k", "Right", "-k", "Right", "-k", "Right", "-k", "Right"]);
        self.run("wtype", &["-k", "Right", "-k", "Right", "-k", "Right"]);
        std::thread::sleep(Duration::from_secs(2));
        self.run("wtype", &["-k", "Escape"]);
        self.expect("results with a check mark", is_marked);
    }

    fn download(&mut self, folder: &Path) {
        self.open(314, "no downloads");
        // From the history.
        self.open(270, "history before the download");
        self.click(500, 317);
        self.expect("video to download", |p| share(p, is_green) > 0.3);
        self.run("wtype", &["d"]);
        std::thread::sleep(Duration::from_secs(1));
        self.open(314, "download has started");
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

    fn change_settings(&mut self, folder: &Path) {
        self.open(772, "settings, sites");
        self.click(330, 114);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("settings, privacy", |_| true);
        self.run("wtype", &["?"]);
        std::thread::sleep(Duration::from_millis(500));
        self.expect("settings, keys", |_| true);
        let corrects = || {
            let library = Library::open(&folder.join("library.db")).unwrap();
            !library.settings().has("wrong_colors")
        };
        assert!(corrects());
        // The first one after the tabs.
        self.press(5);
        self.wait_until("colors stay wrong", || !corrects());
        std::thread::sleep(Duration::from_millis(300));
        self.expect("settings, colors stay wrong", |_| true);
        self.press(5);
        self.wait_until("colors are corrected", corrects);
        self.press(4);
        self.expect("settings, about", |_| true);
        // The last button.
        self.press(-1);
        self.expect("licenses", |_| true);
        // The first one after the tabs and the way back.
        self.press(6);
        self.expect("text of a license", |p| share(p, is_menu) > 0.4);
    }

    /// Presses something in the settings with the keyboard: the button that is this many steps from the
    /// first one, or from the last one if it is negative.
    fn press(&mut self, steps: i32) {
        // Nothing is here, so nothing has the focus after it. It is right of the tabs, which can be this far up when
        // the page is scrolled, and between the columns.
        self.click(740, 40);
        std::thread::sleep(Duration::from_millis(200));
        self.tab(steps);
        self.run("wtype", &["-k", "Return"]);
        std::thread::sleep(Duration::from_millis(300));
    }

    fn tab(&self, steps: i32) {
        let key: &[&str] = if steps < 0 {
            &["-M", "shift", "-k", "Tab", "-m", "shift", "-s", "30"]
        } else {
            &["-k", "Tab", "-s", "30"]
        };
        self.run("wtype", &key.repeat(steps.unsigned_abs() as usize));
    }

    /// Waits until the app has done something with its plugins.
    fn wait_for(&mut self, folder: &Path, what: &str, test: impl Fn(&Plugins) -> bool) {
        let start = Instant::now();
        loop {
            let plugins = plugins_now(folder);
            let passed = test(&plugins);
            if passed || start.elapsed() > Duration::from_secs(20) {
                // The window comes after the files.
                std::thread::sleep(Duration::from_millis(500));
                let picture = self.weston.screenshot();
                self.save(what, &picture);
                assert!(passed, "never happened: {what}. {plugins:#?}");
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Makes the window this much of the screen.
    fn set_width(&self, width: &str) {
        let folder = self.weston.socket().parent().unwrap().to_owned();
        let files = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path());
        let is_niri = |path: &PathBuf| {
            path.extension().is_some_and(|extension| extension == "sock")
                && path.file_name().unwrap().to_string_lossy().starts_with("niri.")
        };
        let socket = files.into_iter().find(is_niri).expect("niri has a socket");
        let mut niri = Command::new("niri");
        niri.args(["msg", "action", "set-column-width", width]).env("NIRI_SOCKET", socket);
        assert!(niri.output().unwrap().status.success());
    }

    /// Everything with a repo. Before those of the plugin are 4 tabs, and two buttons for
    /// each of the 3 other sites. On its own page, they are 4 tabs, the way back and 3 settings.
    fn manage_plugins(&mut self, folder: &Path) {
        const REPO: &str = "https://plugins.test/someone/";
        const HOSTS: (&str, &str) = ("", "");
        let (net, author, stranger) = (repo::Net::default(), repo::key(), repo::key());
        let publish = |key, version, hosts| {
            net.publish(REPO, key, "lantern", version, hosts);
            std::fs::create_dir_all(folder.join("net")).unwrap();
            for (url, file) in net.files.lock().unwrap().iter() {
                std::fs::write(folder.join("net").join(fake::net_file(url)), file).unwrap();
            }
        };
        publish(&author, 1, HOSTS);
        // The first tab.
        self.click(246, 94);
        std::thread::sleep(Duration::from_millis(300));

        // The last one is the field for an address.
        self.press(-1);
        self.run("wtype", &["https://nowhere.test/", "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("repo that isn't there", |p| warns(p, 0..1000));
        self.run("wtype", &["-M", "ctrl", "-k", "a", "-m", "ctrl", REPO, "-k", "Return"]);
        self.wait_for(folder, "added a repo", |now| now.repos.len() == 2 && now.offered.len() == 1);

        // The question has a second button below the first one.
        let asks = |p: &image::RgbImage| (300..990).any(|y| is_pink(p.get_pixel(320, y).0));
        self.press(11);
        self.expect("asks before installing", asks);
        assert!(lantern(&plugins_now(folder)).is_none(), "installed without asking");
        // It closes the question, and not the page.
        self.run("wtype", &["-k", "Escape"]);
        self.expect("no question", |p| !asks(p) && is_pink(p.get_pixel(5, 965).0));
        self.press(11);
        self.expect("asks again", asks);
        self.set_width("45%");
        // What is behind it.
        self.expect("asks in a narrow window", |p| {
            let [r, g, b] = p.get_pixel(1200, 500).0;
            r == g && g == b
        });
        self.set_width("100%");
        self.expect("wide again", asks);
        self.tab(1);
        self.run("wtype", &["-k", "Return"]);
        self.wait_for(folder, "installed", |now| lantern(now).is_some_and(|it| it.version == 1));

        // Past its own two buttons.
        publish(&author, 2, ("new.test", "cdn.new.test"));
        self.press(13);
        self.wait_for(folder, "update waits", |now| {
            lantern(now).is_some_and(|it| it.version == 1 && it.waiting.is_some())
        });
        self.press(11);
        self.wait_for(folder, "updated", |now| lantern(now).is_some_and(|it| it.version == 2));
        self.press(11);
        self.expect("page of the plugin", |_| true);
        self.press(9);
        self.wait_for(folder, "went back", |now| {
            lantern(now).is_some_and(|it| it.version == 1 && it.skipped == Some(2))
        });

        self.run("wtype", &["-k", "Escape"]);
        publish(&stranger, 3, HOSTS);
        self.press(13);
        self.wait_for(folder, "refused an update", |now| {
            lantern(now).is_some_and(|it| it.version == 1 && it.problem.is_some())
        });
        self.expect("says why", |p| warns(p, 540..600));

        self.press(11);
        self.press(9);
        self.expect("asks before removing", asks);
        assert!(lantern(&plugins_now(folder)).is_some(), "removed without asking");
        self.tab(1);
        self.run("wtype", &["-k", "Return"]);
        self.wait_for(folder, "removed", |now| lantern(now).is_none());
        // The one before the field.
        self.press(-2);
        self.wait_for(folder, "removed the repo", |now| now.repos.len() == 1);
    }

    fn use_account(&mut self, folder: &Path) {
        self.open(226, "playlists with the favourites");
        self.click(380, 180);
        // Only Alpha has an account.
        self.expect("favourites", |p| has(p, is_blue) && !has(p, is_red));
        self.open(772, "settings again");
        // The settings of Alpha.
        self.press(5);
        self.expect("account of a site", |_| true);
        for (y, share) in [(373, Some(Share::More)), (332, None)] {
            self.click(1200, 250);
            self.expect("how many places it gets", |_| true);
            self.click(1200, y);
            self.wait_until("the site gets other places", || {
                let core = runtime().block_on(fake::core(folder));
                core.library().settings().shares.get("alpha").copied() == share
            });
        }
        // Copies the subscriptions.
        self.press(6);
        std::thread::sleep(Duration::from_secs(1));
        self.expect("copied subscriptions", |_| true);
    }

    fn wait_until(&self, what: &str, test: impl Fn() -> bool) {
        let start = Instant::now();
        while !test() {
            assert!(start.elapsed() < Duration::from_secs(20), "never happened: {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Replaces what is in the focused field, and confirms it.
    fn fill(&self, words: &str) {
        self.run("wtype", &["-M", "ctrl", "-k", "a", "-m", "ctrl", words, "-k", "Return"]);
        std::thread::sleep(Duration::from_secs(1));
    }

    /// Everything that a site can need: a server, a token and options.
    fn set_up_site(&mut self, folder: &Path) {
        let core = || runtime().block_on(fake::core(folder));
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(300));
        self.press(9);
        self.expect("site without a server", |_| true);
        self.press(6);
        self.fill("http://192.0.2.1");
        self.expect("says that it needs HTTPS", |p| warns(p, 300..500));
        self.fill("192.0.2.1:8443/login");
        self.expect("server is saved", |p| !warns(p, 300..500));
        assert_eq!(core().site("gamma").unwrap().server(), Some("https://192.0.2.1:8443"));

        self.press(7);
        self.press(8);
        self.fill("7");
        self.expect("says what fits", |p| warns(p, 300..700));
        self.fill("50");
        let values = core().plugin_settings("gamma");
        assert_eq!(values[1].value, Some(SettingValue::Toggle(true)));
        assert_eq!(values[2].value, Some(SettingValue::Number(50)));

        self.press(10);
        self.fill("s3cret");
        self.expect("logged in with a token", |_| true);
        assert!(core().is_logged_in("gamma") && !core().sends_watched("gamma"));
        // After copying the subscriptions and logging out.
        self.press(11);
        self.expect("tells the site", |_| true);
        assert!(core().sends_watched("gamma") && !core().sends_likes("gamma"));
        self.press(12);
        self.expect("tells the site about likes too", |_| true);
        assert!(core().sends_likes("gamma") && !core().sends_subscriptions("gamma"));
        self.press(13);
        self.expect("tells the site about subscriptions too", |_| true);
        assert!(core().sends_subscriptions("gamma"));
        self.run("wtype", &["-k", "Escape"]);
        std::thread::sleep(Duration::from_millis(300));
    }

    fn tell_the_site(&mut self, folder: &Path) {
        self.open(94, "home before telling a site");
        self.run("wtype", &["/"]);
        std::thread::sleep(Duration::from_millis(300));
        self.run("wtype", &["https://gamma.test/video/a-2", "-k", "Return"]);
        self.expect("video of the site that wants to know", |p| share(p, is_green) > 0.2);
        std::thread::sleep(Duration::from_secs(1));
        self.click(814, 710);
        std::thread::sleep(Duration::from_millis(300));
        self.expect("liked", |_| true);
        self.run("wtype", &["-k", "space"]);
        self.wait_until("the site knows", || {
            let told = fake::told(folder);
            told.contains("likes a-2: true") && told.contains("watched a-2")
        });
        for follows in [true, false] {
            self.run("wtype", &["s"]);
            self.wait_until("the site knows who is followed", || {
                let told = fake::told(folder);
                told.lines().any(|line| {
                    line.starts_with("follows FollowTarget::Creator(")
                        && line.ends_with(&format!(": {follows}"))
                })
            });
        }
    }

    fn lock(&mut self) {
        self.click(330, 114);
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

/// In the format of `licenses.sh`, which takes too long for a test.
fn made_up_licenses(folder: &Path) -> PathBuf {
    let list = serde_json::json!({
        "libraries": [
            { "name": "one", "artifactVersion": "1.2.3", "website": "https://one.test", "licenses": ["long"] },
            // A font has no version.
            { "name": "Another", "licenses": ["long", "short"] },
        ],
        "licenses": {
            "long": { "name": "A long license", "content": "Do what you want.\n".repeat(80) },
            "short": { "name": "A short one", "content": "The same." },
        },
    });
    let file = folder.join("licenses.json");
    std::fs::write(&file, list.to_string()).unwrap();
    file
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

/// Whether the button of the first page is there, and nothing from the sites.
fn is_welcome(picture: &image::RgbImage) -> bool {
    is_pink(picture.get_pixel(455, 745).0) && !has(picture, is_blue) && !has(picture, is_red)
}

fn is_white([r, g, b]: Rgb) -> bool {
    [r, g, b].iter().all(|&part| part > 235)
}

/// Whether there is a warning between these heights.
fn warns(picture: &image::RgbImage, heights: std::ops::Range<u32>) -> bool {
    let yellow = [0xff, 0xd2, 0x7a];
    picture.enumerate_pixels().any(|(_, y, pixel)| heights.contains(&y) && pixel.0 == yellow)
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
