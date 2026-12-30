//! Starts the app.

use std::path::PathBuf;

use curiosa_core::{Core, Library, Setup};

/// `curiosa [words to search for, or the address of a video]`
///
/// `RUST_LOG=curiosa=info` tells what the sites answer and how videos play. With `debug`, it has every
/// call and request of the plugins too, and what they couldn't read on a page. Neither has titles or
/// whole addresses.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    log::info!("{}", curiosa::NAME);

    let data = std::env::var_os("XDG_DATA_HOME").filter(|folder| !folder.is_empty());
    let data = data.map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".local/share")));
    let data = data.ok_or("there is no home folder")?.join("curiosa");
    let setup = Setup {
        // The plugins that come with the app.
        bundled: std::env::var_os("CURIOSA_PLUGINS").map(PathBuf::from),
        own: Some(data.join("plugins")),
        installed: Some(data.join("plugins-from-repos")),
        ..Setup::default()
    };
    let library = Library::open(&data.join("library.db"))?;

    let runtime = tokio::runtime::Runtime::new()?;
    let core = runtime.block_on(Core::load(setup, library))?;
    let words = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    curiosa::run(core, &words)?;
    Ok(())
}
