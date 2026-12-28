//! Reads the real sites' lists of videos that were made with AI, as the app does once a day, and then says
//! how many videos a search hides.
//!
//! ```sh
//! cargo run -p curiosa-core --example ai -- FOLDER_WITH_PLUGINS [search terms]
//! ```
//!
//! It takes about two minutes, needs no login and saves nothing. It prints no titles, names or addresses,
//! so the output can be shared.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::types::Features;
use curiosa_core::{Core, Library, Search, Setup, What};
use futures_util::StreamExt;

#[tokio::main]
async fn main() {
    env_logger::init();
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(arguments.next().expect("the folder with the plugins"));
    let words = arguments.next().unwrap_or_else(|| "ai".into());
    let library = Library::in_memory().unwrap();
    let core = Core::load(Setup { own: Some(folder), ..Setup::default() }, library).await;
    let core = core.unwrap();
    // The others have nothing to read here.
    let sites = core.sites();
    let without = sites.iter().filter(|site| !site.info().features.contains(Features::AI_VIDEOS));
    let without: Vec<_> = without.map(|site| site.info().id.clone()).collect();
    core.library().change_settings(|settings| settings.sites_off = without).unwrap();

    let start = Instant::now();
    let mut checks = core.check_subscriptions(Duration::ZERO).unwrap();
    while let Some(checked) = checks.next().await {
        let time = start.elapsed().as_secs();
        println!("{}, {:?}: {:?} new after {time} s", checked.site, checked.what, checked.result);
        if checked.result.is_err() {
            return;
        }
    }
    tokio::time::sleep(Duration::from_secs(10)).await;
    let what = What::Search(Search::new(words));
    let mut feed = core.feed(what.clone());
    for request in feed.more() {
        let site = request.site.clone();
        let page = core.page(&what, request).await.map_err(Arc::new);
        if let Err(error) = &page {
            println!("{site}: the search failed: {error:?}");
        }
        feed.loaded(&site, page, true);
    }
    println!("a search shows {} videos and hides {}", feed.videos().len(), feed.hidden());
}
