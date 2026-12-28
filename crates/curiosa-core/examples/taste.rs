//! Says how well the recommendations fit someone, see `docs/recommendations.md`.
//!
//! ```sh
//! cargo run --release -p curiosa-core --example taste -- LIBRARY FOLDER_WITH_PLUGINS
//! ```
//!
//! The app's library is `~/.local/share/curiosa/library.db`. It is copied before reading. No site is asked,
//! and only numbers are printed, so the output can be shared.

use std::path::PathBuf;

use curiosa_core::{Core, Library, Setup};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let mut arguments = std::env::args().skip(1).map(PathBuf::from);
    let (Some(file), Some(plugins)) = (arguments.next(), arguments.next()) else {
        return Err("usage: taste LIBRARY FOLDER_WITH_PLUGINS".into());
    };
    // The app can be older, and must still be able to open its own.
    let copy = tempfile::tempdir()?;
    for end in ["", "-wal"] {
        let name = |file: &std::path::Path| {
            let mut name = file.as_os_str().to_owned();
            name.push(end);
            PathBuf::from(name)
        };
        let from = name(&file);
        if from.exists() {
            std::fs::copy(from, name(&copy.path().join("library.db")))?;
        }
    }
    let library = Library::open(&copy.path().join("library.db"))?;
    let core = Core::load(Setup { own: Some(plugins), ..Setup::default() }, library).await?;
    let Some(measured) = core.measure_recommendations()? else {
        println!("There are too few videos that someone likes, or no lists of sites yet.");
        return Ok(());
    };
    println!("{} videos that someone likes, {} with tags", measured.videos, measured.with_tags);
    println!("ranked among {} others", measured.others);
    println!("in the middle, {:.3} of them were better (chance: 0.5)", measured.median);
    println!("{:.3} were in the first tenth (chance: 0.1)", measured.in_first_tenth);
    Ok(())
}
