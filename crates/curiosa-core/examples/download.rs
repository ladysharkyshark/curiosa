//! Downloads a video from every site, and says how it went, without titles or addresses.
//!
//! ```sh
//! cargo run -p curiosa-core --example download -- PLUGINS FOLDER [HEIGHT] [OPTIONS]
//! ```
//!
//! - `--site ID` uses only this site.
//! - `--minutes N` takes a video that is at least this long. Without it, a short one is enough.
//! - `--hls` leaves out ordinary files, which otherwise come first at the same height.
//! - `--stop PERCENT` ends the program at once when a download has this much, as if it had crashed.
//!
//! It keeps its list in the folder. If something there isn't finished, it carries on with that, and
//! doesn't look for another video. So running it again after `--stop` tests what a restart does.
//!
//! To lose the network in the middle without disturbing anyone, run it in a network of its own, and
//! switch that off for a while from inside. `pasta` comes from `nixpkgs#passt`, and `ip` from
//! `nixpkgs#iproute2`:
//!
//! ```sh
//! pasta --config-net -- sh -c '(sleep 60; ip link set eth0 down; sleep 300; ip link set eth0 up) & download …'
//! ```
//!
//! The name of the network can be another one, and its routes have to be added again afterwards.

use std::collections::HashSet;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use curiosa_core::types::RequestError;
use curiosa_core::{
    Browser, Core, DownloadState, Fetch, Library, Request, Response, Search, Setup, SiteVideo, What,
};

/// Prints what the core logs.
struct Print;

impl log::Log for Print {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("curiosa")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            println!("{}: {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

/// Says once for each kind of file which server sent it and how long its address works, and sends
/// nothing more after a refusal.
struct Watch {
    browser: Browser,
    hls: bool,
    seen: Mutex<HashSet<String>>,
    refused: AtomicBool,
}

impl Watch {
    fn describe(&self, request: &Request) -> (String, bool) {
        let url = &request.url;
        let name = url.path_segments().and_then(|mut parts| parts.next_back()).unwrap_or("");
        let kind = name.rsplit_once('.').map_or("page", |(_, kind)| kind);
        // Only its end, because the rest can have the visitor's address.
        let host: Vec<_> = url.host_str().unwrap_or("").rsplitn(3, '.').take(2).collect();
        // HLS has its first part in such a file too.
        let in_hls = name.starts_with("init") || url.path().contains(".m3u8");
        (format!("{kind} from {}.{}", host[1..].concat(), host[0]), kind == "mp4" && !in_hls)
    }
}

/// The minutes until the time that an address contains, if there is one.
fn works_for(url: &str) -> Option<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let numbers = url.split(|c: char| !c.is_ascii_digit()).filter(|digits| digits.len() == 10);
    let times = numbers.filter_map(|digits| digits.parse::<u64>().ok());
    let later = times.filter(|time| (now..now + 7 * 24 * 60 * 60).contains(time)).min()?;
    Some((later - now) / 60)
}

impl Fetch for Watch {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            let (what, is_file) = self.describe(&request);
            if self.hls && is_file {
                return Err(RequestError::NotAllowed("a file".into()));
            }
            if self.refused.load(Relaxed) {
                return Err(RequestError::Network("not sent after a refusal".into()));
            }
            let time = works_for(request.url.as_str());
            let response = self.browser.fetch(request).await?;
            if matches!(response.status, 403 | 429) {
                self.refused.store(true, Relaxed);
            }
            let line = format!("{what}: {}", response.status);
            if self.seen.lock().unwrap().insert(line.clone()) {
                match time {
                    Some(time) => println!("{line}, works for {time} minutes"),
                    None => println!("{line}"),
                }
            }
            Ok(response)
        })
    }
}

#[derive(Default)]
struct Options {
    height: Option<u32>,
    site: Option<String>,
    minutes: Option<u32>,
    hls: bool,
    stop: Option<f32>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    log::set_logger(&Print).expect("there is no other logger");
    log::set_max_level(log::LevelFilter::Info);
    let mut arguments = std::env::args().skip(1);
    let plugins = arguments.next().expect("needs the folder with the plugins");
    let folder = PathBuf::from(arguments.next().expect("needs a folder for the videos"));
    let mut options = Options::default();
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
        match argument.as_str() {
            "--site" => options.site = Some(value()?),
            "--minutes" => options.minutes = Some(value()?.parse()?),
            "--hls" => options.hls = true,
            "--stop" => options.stop = Some(value()?.parse()?),
            height => options.height = Some(height.parse()?),
        }
    }

    let fetch = Watch {
        browser: Browser::new()?,
        hls: options.hls,
        seen: Mutex::default(),
        refused: AtomicBool::new(false),
    };
    let setup =
        Setup { own: Some(plugins.into()), fetch: Some(Arc::new(fetch)), ..Setup::default() };
    let core = Core::load(setup, Library::open(&folder.join("downloads.sqlite"))?).await?;
    core.library().change_settings(|settings| settings.download_height = options.height)?;
    let unfinished = core.downloads()?.into_iter().filter(|old| old.state != DownloadState::Done);
    let unfinished: Vec<_> = unfinished.map(|old| old.id).collect();
    if unfinished.is_empty() {
        add(&core, &options, &folder).await?;
    } else {
        println!("carrying on");
        for id in unfinished {
            core.resume_download(id)?;
        }
    }

    let start = Instant::now();
    let mut changes = core.download_changes();
    let show = async {
        let mut last: Option<(Instant, Vec<_>)> = None;
        loop {
            let downloads = core.downloads()?;
            let kinds: Vec<_> =
                downloads.iter().map(|download| std::mem::discriminant(&download.state)).collect();
            // Progress alone would be too much.
            if last.as_ref().is_none_or(|(at, before)| {
                *before != kinds || at.elapsed() >= Duration::from_secs(10)
            }) {
                for download in &downloads {
                    let (site, height) = (&download.video.site, download.height);
                    let (time, size) = (start.elapsed().as_secs(), download.size);
                    println!("{time} s: {site}, {height:?}, {size:?} bytes: {:?}", download.state);
                }
                last = Some((Instant::now(), kinds));
            }
            for download in &downloads {
                if let DownloadState::Running { progress: Some(progress), .. } = download.state
                    && options.stop.is_some_and(|stop| progress * 100.0 >= stop)
                {
                    println!("stopped at {:.1} %", progress * 100.0);
                    std::process::exit(0);
                }
            }
            let over = |state: &DownloadState| {
                matches!(state, DownloadState::Done | DownloadState::Failed(_))
            };
            if downloads.iter().all(|download| over(&download.state)) {
                let failed = downloads.iter().any(|d| matches!(d.state, DownloadState::Failed(_)));
                return if failed { Err("a download failed".into()) } else { Ok(()) };
            }
            changes.next().await;
        }
    };
    tokio::select! {
        () = core.run_downloads() => unreachable!("it never ends"),
        result = show => result,
    }
}

/// Looks for a video on each site.
async fn add(
    core: &Core,
    options: &Options,
    folder: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    // The best quality is often only in HLS.
    let min_height = options.height.filter(|height| *height >= 720);
    let min_duration = options.minutes.map(|minutes| minutes * 60);
    let what = What::Search(Search {
        words: "kiss".into(),
        min_height,
        min_duration,
        ..Search::default()
    });
    for request in core.feed(what.clone()).more() {
        let site = request.site.clone();
        if options.site.as_ref().is_some_and(|only| *only != site) {
            continue;
        }
        let videos = core.page(&what, request).await?.items.into_iter();
        // The shortest that is long enough.
        let videos = videos.filter(|video| video.duration >= min_duration);
        let video = videos.min_by_key(|video| video.duration.unwrap_or(u32::MAX));
        let item = video.ok_or("the search found nothing")?;
        println!("{site}: {} minutes", item.duration.unwrap_or(0) / 60);
        core.download(&SiteVideo { site, item }, folder)?;
    }
    Ok(())
}
