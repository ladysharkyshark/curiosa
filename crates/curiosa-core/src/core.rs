use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::plugin::{LoadError, Plugin, Runtime};
use crate::{Browser, Fetch};

/// All sites. Cheap to clone.
#[derive(Clone)]
pub struct Core(Arc<Sites>);

struct Sites {
    sites: Vec<Arc<Plugin>>,
    failed: Vec<(PathBuf, LoadError)>,
}

/// Why nothing can work.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// WebAssembly does not work here.
    #[error("could not start the plugin runtime: {0}")]
    Runtime(#[from] wasmtime::Error),
    /// HTTP does not work here.
    #[error("could not start the HTTP client: {0}")]
    Http(#[from] wreq::Error),
}

impl Core {
    /// Loads every `.wasm` file in these folders. Folders that don't exist are skipped.
    ///
    /// If two plugins have the same ID, the one from the later folder is used, so that someone can
    /// replace a plugin that came with the app. Needs a Tokio runtime.
    pub async fn load(folders: &[impl AsRef<Path>]) -> Result<Self, StartError> {
        let runtime = Runtime::new()?;
        let fetch: Arc<dyn Fetch> = Arc::new(Browser::new()?);
        let mut sites: Vec<Arc<Plugin>> = Vec::new();
        let mut failed = Vec::new();
        for file in folders.iter().flat_map(|folder| plugins_in(folder.as_ref())) {
            let plugin = match std::fs::read(&file) {
                Ok(wasm) => runtime.load(wasm, fetch.clone()).await,
                Err(error) => Err(LoadError::File(error)),
            };
            match plugin {
                Ok(plugin) => {
                    sites.retain(|other| other.info().id != plugin.info().id);
                    sites.push(Arc::new(plugin));
                }
                Err(error) => {
                    log::error!("{}: {error}", file.display());
                    failed.push((file, error));
                }
            }
        }
        sites.sort_by(|a, b| a.info().id.cmp(&b.info().id));
        Ok(Self(Arc::new(Sites { sites, failed })))
    }

    /// The sites, sorted by ID.
    pub fn sites(&self) -> &[Arc<Plugin>] {
        &self.0.sites
    }

    /// The site with this ID.
    pub fn site(&self, id: &str) -> Option<&Arc<Plugin>> {
        self.sites().iter().find(|site| site.info().id == id)
    }

    /// The files that could not be loaded.
    pub fn failed(&self) -> &[(PathBuf, LoadError)] {
        &self.0.failed
    }
}

fn plugins_in(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|extension| extension == "wasm"))
        .collect();
    files.sort();
    files
}
