//! Runs small apps in a compositor without a screen.
//!
//! Each test is a function that watches from outside, and an app with the same name in `apps`. The
//! app runs in a process of its own, so a crash is noticed.
//!
//! `cargo test --test headless -- picture` runs only the tests with `picture` in their name.

mod apps;
mod idle;
mod weston;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rustix::time::{ClockId, clock_gettime};
use weston::Weston;

const GREEN: [u8; 3] = [0, 255, 0];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const BLACK: [u8; 3] = [0, 0, 0];
const MAGENTA: [u8; 3] = [255, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];

type Test = fn(&Path);

const TESTS: &[(&str, Test)] = &[
    ("picture", picture),
    ("picture_rgb_opt_in", |videos| check_picture(videos, "picture_rgb_opt_in")),
    ("hdr", hdr),
    ("scrolled", scrolled),
    ("cropped", |videos| cropped(Weston::fullscreen(), videos)),
    // Niri moves subsurfaces at other times than Weston.
    ("cropped_in_niri", |videos| cropped(Weston::with_niri(), videos)),
    ("marker_during_capture", marker_during_capture),
    ("hidden", hidden),
    ("awake", awake),
    ("controls", |videos| exits("controls", videos)),
    ("replay", |videos| exits("replay", videos)),
    ("subtitles", subtitles),
    ("subtitle_file", |videos| exits("subtitle_file", videos)),
    ("slow_start", |videos| exits("slow_start", videos)),
    ("missing_subtitle_file", |videos| exits("missing_subtitle_file", videos)),
    ("missing_file", missing_file),
    ("retry", |videos| exits("retry", videos)),
    ("headers", |videos| exits("headers", videos)),
    ("login", |videos| exits("login", videos)),
    ("joined_hls", |videos| joined_hls("joined_hls", videos)),
    ("joined_hls_agent", |videos| joined_hls("joined_hls_agent", videos)),
    ("starts_later", starts_later),
    ("early_speed", |videos| exits("early_speed", videos)),
    ("resize", |videos| exits("resize", videos)),
    ("resize_while_loading", resize_while_loading),
    ("create_and_drop", |videos| exits("create_and_drop", videos)),
    ("stuck", |videos| exits("stuck", videos)),
    ("close_window", |videos| exits("close_window", videos)),
    ("exit_while_playing", |videos| exits("exit_while_playing", videos)),
    ("compositor_dies", compositor_dies),
];

fn main() {
    if let Ok(app) = std::env::var("CURIOSA_TEST_APP") {
        return apps::run(&app);
    }
    // Mesa can schedule a frame this far into the future on headless Weston (#68).
    let seconds = |clock| Duration::try_from(clock_gettime(clock)).unwrap().as_secs_f64();
    let offset = seconds(ClockId::Monotonic) - seconds(ClockId::MonotonicRaw);
    println!("CLOCK_MONOTONIC minus CLOCK_MONOTONIC_RAW: {offset:.6} s");
    let filter = std::env::args().skip(1).find(|argument| !argument.starts_with('-'));
    let videos = tempfile::tempdir().unwrap();
    apps::make_videos(videos.path());

    let mut failed = Vec::new();
    for (name, test) in TESTS {
        if filter.as_ref().is_some_and(|filter| !name.contains(filter.as_str())) {
            continue;
        }
        let start = Instant::now();
        let passed = std::panic::catch_unwind(|| test(videos.path())).is_ok();
        let result = if passed { "ok" } else { "FAILED" };
        println!("test {name} ... {result} ({:.1} s)", start.elapsed().as_secs_f32());
        if !passed {
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}

struct App {
    process: Child,
    lines: Receiver<String>,
}

impl App {
    fn start(name: &str, weston: &Weston, videos: &Path) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        if !weston.uses_niri() {
            // Mesa 26.3.3 sends FIFO timestamps in the wrong clock for headless Weston (#68).
            command.env("MESA_VK_WSI_DEBUG", "nowlts");
        }
        let mut process = command
            .env("CURIOSA_TEST_APP", name)
            .env("CURIOSA_TEST_VIDEOS", videos)
            // Works with a path as well as a name.
            .env("WAYLAND_DISPLAY", weston.socket())
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            // Weston draws on the CPU here, and cannot use buffers from a real GPU. So the app must
            // not use one either: for OpenGL, Vulkan and decoding.
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("VK_LOADER_DRIVERS_SELECT", "*lvp*")
            .env("LIBVA_DRIVER_NAME", "none")
            // GStreamer remembers which decoders exist. This keeps that apart from other apps.
            .env("GST_REGISTRY", videos.join("registry.bin"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = sender.send(line);
            }
        });
        Self { process, lines }
    }

    /// Waits until the app prints this line.
    fn wait_for(&self, expected: &str) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            match self.lines.recv_timeout(Duration::from_secs(60)) {
                Ok(line) if line == expected => return,
                Ok(line) => println!("  {line}"),
                Err(error) => panic!("the app never printed {expected:?}: {error}"),
            }
        }
        panic!("the app never printed {expected:?}");
    }

    fn wait(&mut self) -> std::process::ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                for line in self.lines.try_iter() {
                    println!("  {line}");
                }
                return status;
            }
            if start.elapsed() > Duration::from_secs(60) {
                let lines: Vec<_> = self.lines.try_iter().collect();
                panic!("the app hangs after {lines:#?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The app checks everything itself, and has to exit without an error.
fn exits(name: &str, videos: &Path) {
    let mut weston = Weston::desktop();
    let status = App::start(name, &weston, videos).wait();
    // Iced reports no error when the connection breaks.
    weston.assert_alive();
    assert!(status.success(), "{status}\n{}", weston.log());
}

/// Waits until these places have these colours.
fn expect_colours(weston: &Weston, expected: &[((u32, u32), [u8; 3])]) {
    check_pictures(|| weston.screenshot(), expected);
}

/// A later view can show the same green picture. Stop at the end of the first one.
fn first_picture(lines: &Receiver<String>, capture: impl Fn() -> image::RgbImage, until: &str) {
    check_pictures(
        || {
            for line in lines.try_iter() {
                assert_ne!(line, until, "the first picture was missing before {until:?}");
                println!("  {line}");
            }
            capture()
        },
        &[((400, 300), GREEN)],
    );
}

/// The app changes views while the screenshooter is still encoding the green frame.
fn marker_during_capture(_: &Path) {
    let (sender, lines) = channel();
    first_picture(
        &lines,
        || {
            let picture = image::RgbImage::from_pixel(800, 600, image::Rgb(GREEN));
            sender.send(String::from("hidden")).unwrap();
            picture
        },
        "hidden",
    );
    assert_eq!(lines.try_recv().unwrap(), "hidden");
}

fn check_pictures(capture: impl Fn() -> image::RgbImage, expected: &[((u32, u32), [u8; 3])]) {
    let start = Instant::now();
    loop {
        let picture = capture();
        let wrong: Vec<_> = expected
            .iter()
            .map(|&((x, y), colour)| ((x, y), picture.get_pixel(x, y).0, colour))
            // Video compression and colour conversion change them a little.
            .filter(|(_, found, colour)| {
                found.iter().zip(colour).any(|(found, colour)| found.abs_diff(*colour) > 40)
            })
            .collect();
        if wrong.is_empty() {
            return;
        }
        if start.elapsed() > Duration::from_secs(10) {
            let path = std::env::temp_dir().join("curiosa-video-failed.png");
            picture.save(&path).unwrap();
            panic!("place, found, expected: {wrong:?}. See {}", path.display());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A video with a box on top of it, next to a blue area.
fn picture(videos: &Path) {
    check_picture(videos, "picture");
}

/// The RGB opt-in also has to play on a compositor without any hardware buffers.
fn check_picture(videos: &Path, name: &str) {
    let weston = Weston::fullscreen();
    let app = App::start(name, &weston, videos);
    app.wait_for("playing");
    expect_colours(
        &weston,
        &[
            // The area for the video is 400 × 600, and the video 400 × 300 in the middle of it.
            ((200, 200), GREEN),
            ((5, 155), GREEN),
            ((395, 445), GREEN),
            ((200, 50), BLACK),
            ((200, 550), BLACK),
            ((200, 300), RED),
            ((405, 200), BLUE),
            ((700, 550), BLUE),
        ],
    );
}

/// The compositor gets to know that the video is HDR, and converts it for its SDR screen. Without
/// that, the video would be grey.
fn hdr(videos: &Path) {
    let weston = Weston::with_colour_management();
    let app = App::start("hdr", &weston, videos);
    app.wait_for("playing");
    expect_colours(
        &weston,
        &[((200, 200), WHITE), ((200, 50), BLACK), ((200, 300), RED), ((405, 200), BLUE)],
    );
}

/// A scrolled video, partly under something else and partly outside the window.
fn scrolled(videos: &Path) {
    let weston = Weston::fullscreen();
    let app = App::start("scrolled", &weston, videos);
    app.wait_for("playing");
    expect_colours(
        &weston,
        &[
            // 100 pixels at the top belong to something else.
            ((400, 50), RED),
            ((400, 95), RED),
            ((400, 105), GREEN),
            // The video starts at y = -50, so it ends at 250.
            ((400, 245), GREEN),
            // Cut off instead of smaller, which would be 333 pixels wide.
            ((210, 200), GREEN),
            ((590, 200), GREEN),
            ((400, 255), BLUE),
        ],
    );
}

/// A video that is cut off at the edges of the window, also while it is paused.
fn cropped(weston: Weston, videos: &Path) {
    let mut app = App::start("cropped", &weston, videos);
    app.wait_for("top");
    expect_colours(
        &weston,
        &[
            // The video starts at y = -150.
            ((400, 5), RED),
            ((400, 140), RED),
            ((400, 160), GREEN),
            ((5, 440), GREEN),
            ((795, 440), GREEN),
            ((400, 460), BLACK),
        ],
    );
    app.wait_for("left");
    expect_colours(
        &weston,
        &[
            // It starts at x = -200 and y = 550.
            ((400, 390), BLUE),
            ((10, 410), BLACK),
            ((10, 560), RED),
            ((590, 595), RED),
            ((610, 595), BLUE),
        ],
    );
    app.wait_for("paused");
    expect_colours(
        &weston,
        &[
            // It starts at x = 200 and y = -450.
            ((190, 10), BLUE),
            ((210, 10), GREEN),
            ((795, 140), GREEN),
            ((400, 160), BLACK),
            ((400, 310), BLUE),
        ],
    );
    app.wait_for("only black");
    expect_colours(&weston, &[((400, 490), BLUE), ((5, 505), BLACK), ((400, 595), BLACK)]);
    let status = app.wait();
    assert!(status.success(), "{status}");
}

/// A video that is removed from the view, and comes back.
fn hidden(videos: &Path) {
    let weston = Weston::fullscreen();
    let app = App::start("hidden", &weston, videos);
    app.wait_for("playing");
    first_picture(&app.lines, || weston.screenshot(), "hidden");
    app.wait_for("hidden");
    // The window is transparent there.
    expect_colours(&weston, &[((400, 300), MAGENTA)]);
    app.wait_for("shown");
    expect_colours(&weston, &[((400, 300), GREEN)]);
}

/// The screen stays on while a video plays, but not after it was paused.
fn awake(videos: &Path) {
    // Weston 16.0.0 doesn't tell when it is idle.
    let compositor = Weston::with_niri();
    let app = App::start("awake", &compositor, videos);
    app.wait_for("playing");
    let mut idle = idle::Idle::new(&compositor.socket(), Duration::from_secs(1));
    // It plays for up to 5 seconds.
    assert!(!idle.within(Duration::from_secs(3)), "the screen would turn off");
    app.wait_for("paused");
    assert!(idle.within(Duration::from_secs(5)), "the screen would stay on");
}

/// HLS from a playlist that the app has made, with a header for all requests. The second part starts
/// with a key frame that must not get lost, because nothing else says that the colour changes.
fn joined_hls(name: &str, videos: &Path) {
    let weston = Weston::fullscreen();
    let app = App::start(name, &weston, videos);
    app.wait_for("playing");
    first_picture(&app.lines, || weston.screenshot(), "second part");
    app.wait_for("second part");
    expect_colours(&weston, &[((400, 300), BLUE)]);
}

/// A video that doesn't start at its beginning never shows a picture from there, also if the other place
/// takes a while to load.
fn starts_later(videos: &Path) {
    let weston = Weston::fullscreen();
    let _app = App::start("starts_later", &weston, videos);
    let start = Instant::now();
    loop {
        let [red, green, blue] = weston.screenshot().get_pixel(400, 300).0;
        if blue > 200 && red < 60 && green < 60 {
            return;
        }
        assert!(green < 60 || red > 60, "the start is visible: {red}, {green}, {blue}");
        assert!(start.elapsed() < Duration::from_secs(30), "there is no picture");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Without a picture, the video is black instead of transparent.
fn missing_file(videos: &Path) {
    let weston = Weston::fullscreen();
    let mut app = App::start("missing_file", &weston, videos);
    app.wait_for("failed");
    expect_colours(&weston, &[((400, 300), BLACK)]);
    let status = app.wait();
    assert!(status.success(), "{status}");
}

/// The app checks the text, and this checks that it is drawn.
fn subtitles(videos: &Path) {
    let weston = Weston::fullscreen();
    let mut app = App::start("subtitles", &weston, videos);
    app.wait_for("Hello & you");
    let start = Instant::now();
    loop {
        let picture = weston.screenshot();
        let count = |top, bottom| {
            let rows = (top..bottom).flat_map(|y| (0..800).map(move |x| (x, y)));
            rows.filter(|&(x, y)| picture.get_pixel(x, y).0.iter().all(|c| *c > 230)).count()
        };
        // Nothing else in the picture is white.
        if count(500, 600) > 50 && count(0, 500) == 0 {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "no text at the bottom");
    }
    let status = app.wait();
    assert!(status.success(), "{status}");
}

/// The first frames arrive while the size still changes. The video must not get stuck.
fn resize_while_loading(videos: &Path) {
    for _ in 0..15 {
        let weston = Weston::fullscreen();
        let app = App::start("resize_while_loading", &weston, videos);
        app.wait_for("settled");
        expect_colours(&weston, &[((400, 100), GREEN), ((400, 500), GREEN)]);
    }
}

/// The connection breaks while a video plays. Iced then drops its connection before the video.
fn compositor_dies(videos: &Path) {
    use std::os::unix::process::ExitStatusExt;

    for _ in 0..5 {
        let mut weston = Weston::fullscreen();
        let mut app = App::start("compositor_dies", &weston, videos);
        app.wait_for("playing");
        weston.kill();
        app.wait_for("dropped");
        let status = app.wait();
        assert_eq!(status.signal(), None, "{status}");
    }
}
