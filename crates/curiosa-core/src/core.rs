use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;

use crate::download::Downloads;
use crate::feed::{Feed, PageRequest, What};
use crate::plugin::{LoadError, Runtime};
use crate::types::{CommentPage, Creator, Features, Link, RequestError, Video, VideoPage};
use crate::{
    Answer, Browser, CallError, Fetch, Library, LibraryError, Search, Site, SiteCreator, SiteVideo,
};

/// How many creators to look at at once. More could look like an attack to a site.
const CHECKS: usize = 4;

/// Everything that the apps for Linux and Android share: the sites, and the [`Library`]. Cheap to
/// clone.
///
/// Sites are named by their ID. The calls to them need a Tokio runtime, and dropping one cancels it.
/// All of them fail with [`CallError::NoPlugin`] if there is no such site.
#[derive(Clone)]
pub struct Core(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    sites: Vec<Arc<dyn Site>>,
    failed: Vec<(PathBuf, LoadError)>,
    library: Library,
    pub(crate) downloads: Downloads,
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

/// What [`Core::check_subscriptions`] found.
#[derive(Debug, Default)]
pub struct Checked {
    /// How many videos are new.
    pub new: u32,
    /// The creators that could not be checked.
    pub failed: Vec<(SiteCreator, CallError)>,
}

impl Core {
    /// Loads every `.wasm` file in these folders. Folders that don't exist are skipped.
    ///
    /// If two plugins have the same ID, the one from the later folder is used, so that someone can
    /// replace a plugin that came with the app. Needs a Tokio runtime.
    pub async fn load(folders: &[impl AsRef<Path>], library: Library) -> Result<Self, StartError> {
        let runtime = Runtime::new()?;
        let fetch: Arc<dyn Fetch> = Arc::new(Browser::new()?);
        let mut sites: Vec<Arc<dyn Site>> = Vec::new();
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
        Ok(Self(Arc::new(Inner { sites, failed, library, downloads: Downloads::default() })))
    }

    /// Uses these sites instead of plugins. For tests.
    pub fn with_sites(sites: Vec<Arc<dyn Site>>, library: Library) -> Self {
        Self(Arc::new(Inner { sites, failed: vec![], library, downloads: Downloads::default() }))
    }

    /// History, subscriptions, playlists and settings.
    pub fn library(&self) -> &Library {
        &self.0.library
    }

    /// All sites, also the ones that are turned off in the settings.
    pub fn sites(&self) -> &[Arc<dyn Site>] {
        &self.0.sites
    }

    /// The site with this ID.
    pub fn site(&self, id: &str) -> Option<&Arc<dyn Site>> {
        self.sites().iter().find(|site| site.info().id == id)
    }

    /// The name of a site, or its ID if its plugin is gone.
    pub fn site_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.site(id).map_or(id, |site| &site.info().name)
    }

    /// The files that could not be loaded.
    pub fn failed(&self) -> &[(PathBuf, LoadError)] {
        &self.0.failed
    }

    /// A list from all sites that are turned on. Without those that need a login and have none, which
    /// for [`What::Favourites`] is all of them.
    pub fn feed(&self, what: What) -> Feed {
        let off = self.library().settings().sites_off;
        let sites = self.sites().iter().filter(|site| {
            let info = site.info();
            let favourites = what == What::Favourites;
            let needs_login = favourites || info.features.contains(Features::NEEDS_ACCOUNT);
            !off.contains(&info.id)
                && (!favourites || info.features.contains(Features::FAVOURITES))
                && (!needs_login || self.is_logged_in(&info.id))
        });
        let ids: Vec<_> = sites.map(|site| site.info().id.clone()).collect();
        Feed::new(what, ids)
    }

    /// Gets a page for a [`Feed`].
    pub fn page(&self, what: &What, request: PageRequest) -> Answer<'static, VideoPage> {
        let PageRequest { site, cursor } = request;
        match what {
            What::Home => self.call(&site, |site| async move { site.home(cursor).await }),
            What::Search(search) => self.search(&site, search, cursor),
            What::Favourites => {
                self.call_logged_in(&site, |site| async move { site.favourites(cursor).await })
            }
            What::Creator { id, .. } => self.creator_videos(&site, id.clone(), cursor),
        }
    }

    /// Searches one site.
    pub fn search(
        &self,
        site: &str,
        search: &Search,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        let search = search.clone();
        self.call(site, |site| async move {
            let query = search.query(site.info(), now());
            site.search(query, cursor).await
        })
    }

    /// Details and streams of a video, the stream to try first at the front. Call it again when the
    /// streams' addresses expire.
    pub fn video(&self, site: &str, id: String) -> Answer<'static, Video> {
        let library = self.library().clone();
        self.call(site, |site| async move {
            let video = site.video(id.clone()).await;
            let result = library.looked_up(&site.info().id, &id, video.as_ref());
            log_problem(result);
            video
        })
    }

    /// Details of a creator.
    pub fn creator(&self, site: &str, id: String) -> Answer<'static, Creator> {
        let library = self.library().clone();
        self.call(site, |site| async move {
            let creator = site.creator(id).await?;
            let item = creator.item.clone();
            log_problem(
                library.looked_up_creator(&SiteCreator { site: site.info().id.clone(), item }),
            );
            Ok(creator)
        })
    }

    /// A creator's videos, newest first.
    pub fn creator_videos(
        &self,
        site: &str,
        id: String,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        self.call(site, |site| async move { site.creator_videos(id, cursor).await })
    }

    /// Comments on a video. [`Comments`](crate::Comments) puts the pages together.
    pub fn comments(
        &self,
        site: &str,
        video: String,
        cursor: Option<String>,
    ) -> Answer<'static, CommentPage> {
        self.call(site, |site| async move { site.comments(video, cursor).await })
    }

    /// Downloads the picture of a creator, or another one that a site named. For videos, use
    /// [`thumbnail`](Self::thumbnail).
    pub fn image(&self, site: &str, url: String) -> Answer<'static, Vec<u8>, RequestError> {
        match self.site(site).cloned() {
            Some(site) => Box::pin(async move { site.image(&url).await }),
            None => Box::pin(async { Err(RequestError::Network("there is no plugin".into())) }),
        }
    }

    /// The picture of a video.
    ///
    /// The library keeps the ones of its own videos, so they work without network. If an address from
    /// the library has expired, this asks the site for a new one.
    pub fn thumbnail(&self, video: &SiteVideo) -> Answer<'static, Vec<u8>, RequestError> {
        let (core, SiteVideo { site, item }) = (self.clone(), video.clone());
        Box::pin(async move {
            let library = core.library();
            match library.picture(&site, &item.id) {
                Ok(Some(picture)) => return Ok(picture),
                Ok(None) => {}
                result => log_problem(result.map(drop)),
            }
            let result = match item.thumbnail {
                Some(url) => core.image(&site, url).await,
                None => Err(RequestError::Status(404)),
            };
            let expired = matches!(result, Err(RequestError::Status(400..500)));
            let picture = match result {
                Err(_) if expired && library.has_video(&site, &item.id).unwrap_or(false) => {
                    let video = core.video(&site, item.id.clone()).await;
                    let url = video.ok().and_then(|video| video.item.thumbnail);
                    core.image(&site, url.ok_or(RequestError::Status(404))?).await?
                }
                result => result?,
            };
            log_problem(library.save_picture(&site, &item.id, &picture));
            Ok(picture)
        })
    }

    /// The site that knows an address, and what is there.
    pub fn find(&self, url: String) -> Answer<'static, Option<(String, Link)>> {
        let core = self.clone();
        Box::pin(async move {
            for site in core.sites() {
                match site.parse_url(&url).await {
                    Ok(Some(link)) => return Ok(Some((site.info().id.clone(), link))),
                    Ok(None) => {}
                    Err(error) => log::warn!("{}: {error}", site.info().id),
                }
            }
            Ok(None)
        })
    }

    /// Looks for new videos of the creators that were not checked for this long. This can take a
    /// while, and what was found is saved right away.
    ///
    /// Fails if the library is incognito.
    pub fn check_subscriptions(&self, age: Duration) -> Answer<'static, Checked, LibraryError> {
        let core = self.clone();
        Box::pin(async move {
            let library = core.library();
            if library.incognito() {
                return Err(LibraryError::Incognito);
            }
            let off = library.settings().sites_off;
            let mut creators = library.unchecked(age)?;
            creators.retain(|creator| !off.contains(&creator.site));
            let checks = creators.into_iter().map(|creator| {
                let page = core.creator_videos(&creator.site, creator.item.id.clone(), None);
                async move { (creator, page.await) }
            });
            let mut checks = futures_util::stream::iter(checks).buffer_unordered(CHECKS);
            let mut checked = Checked::default();
            while let Some((creator, page)) = checks.next().await {
                match page {
                    Ok(page) => checked.new += library.checked(&creator, &page.items)?,
                    Err(error) => checked.failed.push((creator, error)),
                }
            }
            Ok(checked)
        })
    }

    /// Uses someone's login, if there is one.
    fn call<T, F>(&self, site: &str, call: impl FnOnce(Arc<dyn Site>) -> F) -> Answer<'static, T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallError>> + Send + 'static,
    {
        match (self.site(site).cloned(), self.login(site)) {
            (None, _) => Box::pin(async { Err(CallError::NoPlugin) }),
            (Some(_), Some(login)) => login.call(call),
            (Some(site), None) if site.info().features.contains(Features::NEEDS_ACCOUNT) => {
                Box::pin(async { Err(CallError::LoggedOut) })
            }
            (Some(site), None) => Box::pin(call(site)),
        }
    }
}

/// For what is only nice to have.
pub(crate) fn log_problem(result: Result<(), LibraryError>) {
    if let Err(error) = result {
        log::warn!("{error}");
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn plugins_in(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|extension| extension == "wasm"))
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests;
