//! Downloads a video from every site, and says how it went, without titles or addresses.
//!
//! `cargo run -p curiosa-core --example download -- PLUGINS FOLDER [HEIGHT]`

use std::path::PathBuf;

use curiosa_core::{Core, DownloadState, Library, Search, Setup, SiteVideo, What};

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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    log::set_logger(&Print).expect("there is no other logger");
    log::set_max_level(log::LevelFilter::Info);
    let mut arguments = std::env::args().skip(1);
    let plugins = arguments.next().expect("needs the folder with the plugins");
    let folder = PathBuf::from(arguments.next().expect("needs a folder for the videos"));
    let height = arguments.next().map(|height| height.parse::<u32>()).transpose()?;

    let core =
        Core::load(Setup { own: Some(plugins.into()), ..Setup::default() }, Library::in_memory()?)
            .await?;
    core.library().change_settings(|settings| settings.download_height = height)?;
    // The best quality is often only in HLS.
    let min_height = height.filter(|height| *height >= 720);
    let what = What::Search(Search { words: "kiss".into(), min_height, ..Search::default() });
    for request in core.feed(what.clone()).more() {
        let site = request.site.clone();
        let videos = core.page(&what, request).await?.items;
        // Short ones are enough.
        let video = videos.into_iter().min_by_key(|video| video.duration.unwrap_or(u32::MAX));
        let item = video.ok_or("the search found nothing")?;
        core.download(&SiteVideo { site, item }, &folder)?;
    }

    let mut changes = core.download_changes();
    let show = async {
        loop {
            let downloads = core.downloads()?;
            for download in &downloads {
                let (site, height) = (&download.video.site, download.height);
                println!("{site}, {height:?}, {:?} bytes: {:?}", download.size, download.state);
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
