use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::checks::Paces;
use crate::download::Downloads;
use crate::feed::{Feed, PageRequest, What};
use crate::library::Question;
use crate::plugin::Runtime;
use crate::plugin_settings::has_server;
use crate::plugins::Loaded;
use crate::repo::OWN_KEY;
use crate::sends::Sends;
use crate::shorts::ShortStreams;
use crate::types::{
    Codec, CommentPage, Creator, Features, Link, Media, RequestError, Video, VideoPage,
};
use crate::{
    Answer, Browser, CallError, Cookies, Library, LibraryError, PluginError, Search, Setup, Site,
    SiteCreator, SiteVideo, intro, stream,
};

/// A list doesn't wait longer than this only to be mixed better.
const MAX_SIZE_WAIT: Duration = Duration::from_secs(3);

/// Everything that the apps for Linux and Android share: the sites, and the [`Library`]. Cheap to
/// clone.
///
/// Sites are named by their ID. The calls to them need a Tokio runtime, and dropping one cancels it.
/// All of them fail with [`CallError::NoPlugin`] if there is no such site.
#[derive(Clone)]
pub struct Core(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    pub(crate) loaded: Loaded,
    pub(crate) library: Library,
    pub(crate) downloads: Downloads,
    pub(crate) paces: Paces,
    pub(crate) sends: Sends,
    /// Those of the sites that someone is logged in to, by ID.
    pub(crate) cookies: Mutex<HashMap<String, Cookies>>,
    pub(crate) slow_codecs: Vec<Codec>,
    pub(crate) short_streams: ShortStreams,
    /// Which videos start with the intro of their site, by site and ID.
    intros: Mutex<HashMap<(String, String), bool>>,
    /// While a site is asked for the new address of a picture.
    looking_up: tokio::sync::Mutex<()>,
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
    /// Loads all plugins. Folders that don't exist are skipped. Which file is used if several have the
    /// same ID is in `docs/plugin-repos.md`. Needs a Tokio runtime.
    pub async fn load(setup: Setup, library: Library) -> Result<Self, StartError> {
        let runtime = Runtime::with_config(setup.wasmtime.clone().unwrap_or_default())?;
        let fetch = match &setup.fetch {
            Some(fetch) => fetch.clone(),
            None => Arc::new(Browser::new()?),
        };
        let setup = Setup { key: setup.key.or_else(|| Some(OWN_KEY.into())), ..setup };
        let slow_codecs = setup.slow_codecs.clone();
        let loaded = Loaded::load(setup, runtime, fetch, &library).await;
        Ok(Self::new(loaded, library, slow_codecs))
    }

    /// Uses these sites instead of plugins. For tests.
    pub fn with_sites(sites: Vec<Arc<dyn Site>>, library: Library) -> Self {
        Self::new(Loaded::only(sites), library, vec![])
    }

    fn new(loaded: Loaded, library: Library, slow_codecs: Vec<Codec>) -> Self {
        Self(Arc::new(Inner {
            loaded,
            library,
            downloads: Downloads::default(),
            paces: Paces::default(),
            sends: Sends::default(),
            cookies: Mutex::default(),
            slow_codecs,
            short_streams: ShortStreams::default(),
            intros: Mutex::default(),
            looking_up: tokio::sync::Mutex::default(),
        }))
    }

    /// History, subscriptions, playlists and settings.
    pub fn library(&self) -> &Library {
        &self.0.library
    }

    /// All sites, also the ones that are turned off in the settings. They change when a plugin is
    /// installed, updated or removed, or its settings change, see [`plugin_changes`](Self::plugin_changes).
    pub fn sites(&self) -> Vec<Arc<dyn Site>> {
        let values = self.library().settings().plugins;
        let with_settings = |site: Arc<dyn Site>| {
            let values = values.get(&site.info().id);
            values.and_then(|values| site.with_settings(values)).unwrap_or(site)
        };
        self.0.loaded.sites().into_iter().map(with_settings).collect()
    }

    /// The site with this ID, with the plugin and the settings that it has now.
    pub fn site(&self, id: &str) -> Option<Arc<dyn Site>> {
        self.sites().into_iter().find(|site| site.info().id == id)
    }

    /// The name of a site, or its ID if its plugin is gone.
    pub fn site_name(&self, id: &str) -> String {
        self.site(id).map_or_else(|| id.into(), |site| site.info().name.clone())
    }

    /// The files that could not be loaded at the start.
    pub fn failed(&self) -> &[(PathBuf, PluginError)] {
        &self.0.loaded.failed
    }

    /// A list from all sites that are turned on. Without those that need the address of a server and
    /// have none, and without those that need a login and have none, which
    /// for [`What::Favourites`] is all of them.
    pub fn feed(&self, what: What) -> Feed {
        let off = self.library().settings().sites_off;
        let sites = self.sites().into_iter().filter(|site| {
            let info = site.info();
            let favourites = what == What::Favourites;
            let has = match &what {
                What::Home(section) => info.features.contains(section.feature()),
                What::Favourites => info.features.contains(Features::FAVOURITES),
                What::Search(_) => info.features.contains(Features::SEARCH),
                What::Shorts => info.features.contains(Features::SHORTS),
                What::Niche { .. } => info.features.contains(Features::NICHES),
                What::Creator { .. } => true,
            };
            let needs_login = favourites || info.features.contains(Features::NEEDS_ACCOUNT);
            !off.contains(&info.id)
                && (!has_server(info) || site.server().is_some())
                && has
                && (!needs_login || self.is_logged_in(&info.id))
        });
        let ids: Vec<_> = sites.map(|site| site.info().id.clone()).collect();
        Feed::new(what, ids, self.library().clone())
    }

    /// Gets a page for a [`Feed`].
    ///
    /// For a while, this returns what the site answered before, like everything here except
    /// [`video`](Self::video) and the calls about accounts. [`ask_again`](Self::ask_again) ends that.
    ///
    /// If it isn't known yet how many videos the site has, this also asks for that, because a [`Feed`]
    /// needs it to mix the sites.
    pub fn page(&self, what: &What, request: PageRequest) -> Answer<'static, VideoPage> {
        let PageRequest { site, cursor } = request;
        let size = match what {
            What::Home(_) | What::Search(_) | What::Shorts => self.size(&site),
            What::Favourites | What::Creator { .. } | What::Niche { .. } => None,
        };
        let page = self.page_only(what, &site, cursor);
        let Some((plugin, size)) = size else { return page };
        let library = self.library().clone();
        Box::pin(async move {
            let size = tokio::time::timeout(MAX_SIZE_WAIT, size);
            let (page, size) = tokio::join!(page, size);
            let size = match size {
                Ok(Ok(size)) => Some(size),
                Ok(Err(error)) => {
                    log::info!("{site}: doesn't say how many videos it has: {error}");
                    None
                }
                Err(_) => {
                    log::info!("{site}: takes too long to say how many videos it has");
                    None
                }
            };
            // If nothing works right now, it can be asked again with the next page.
            if size.is_some() || page.is_ok() {
                library.set_size(&site, plugin, size);
            }
            page
        })
    }

    /// Asks how many videos a site has, if it can say that and wasn't asked yet. Also returns which plugin
    /// is asked.
    fn size(&self, id: &str) -> Option<(u64, Answer<'static, u64>)> {
        let site = self.site(id)?;
        let has = site.info().features.contains(Features::LIBRARY_SIZE);
        let plugin = site.build();
        (has && !self.library().asked_for_size(id, plugin)).then(|| {
            let ask = || self.ask(id, |site| async move { site.library_size().await });
            (plugin, self.kept(id, Question::Size, None, ask))
        })
    }

    fn page_only(
        &self,
        what: &What,
        site: &str,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        match what {
            What::Home(section) => {
                let section = *section;
                self.kept(site, Question::Home(section), cursor.clone(), || {
                    self.call(site, |site| async move { site.home(section, cursor).await })
                })
            }
            What::Search(search) => self.search(site, search, cursor),
            What::Favourites => self.kept(site, Question::Favourites, cursor.clone(), || {
                self.call_logged_in(site, |site| async move { site.favourites(cursor).await })
            }),
            What::Shorts => self.shorts_page(site, cursor),
            What::Creator { id, .. } => self.creator_videos(site, id.clone(), cursor),
            What::Niche { id, .. } => self.niche_videos(site, id.clone(), cursor),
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
        self.kept(site, Question::Search(search.clone()), cursor.clone(), || {
            self.call(site, |site| async move {
                let query = search.query(site.info(), now());
                site.search(query, cursor).await
            })
        })
    }

    /// Details and streams of a video, the stream to try first at the front. Call it again when the
    /// streams' addresses expire. It always asks the site.
    pub fn video(&self, site: &str, id: String) -> Answer<'static, Video> {
        let (core, library) = (self.clone(), self.library().clone());
        self.call(site, |site| async move {
            let mut video = site.video(id.clone()).await;
            if let Ok(Video { media: Ok(media), .. }) = &mut video {
                stream::avoid(&mut media.streams, &core.0.slow_codecs);
                core.check_intro(&*site, &id, media).await;
            }
            let result = library.looked_up(&site.info().id, &id, video.as_ref());
            log_problem(result);
            if let Ok(video) = &mut video {
                core.0.sends.forget_like(&site.info().id, &video.item.id);
                core.0.sends.opened(&site.info().id, video);
            }
            video
        })
    }

    /// Forgets the intro that a site may have put in front of this video, unless it is really there.
    pub(crate) async fn check_intro(&self, site: &dyn Site, id: &str, media: &mut Media) {
        let Some(intro) = &media.intro else { return };
        let key = (site.info().id.clone(), id.to_owned());
        let intros = || self.0.intros.lock().unwrap_or_else(PoisonError::into_inner);
        let known = intros().get(&key).copied();
        let is_there = match known {
            Some(known) => Some(known),
            None => intro::is_there(site, media, intro).await,
        };
        if let Some(is_there) = is_there {
            intros().insert(key, is_there);
        }
        if is_there != Some(true) {
            media.intro = None;
        }
    }

    /// Details of a creator.
    pub fn creator(&self, site: &str, id: String) -> Answer<'static, Creator> {
        let library = self.library().clone();
        self.kept(site, Question::Creator(id.clone()), None, || {
            self.call(site, |site| async move {
                let creator = site.creator(id).await?;
                let item = creator.item.clone();
                log_problem(
                    library.looked_up_creator(&SiteCreator { site: site.info().id.clone(), item }),
                );
                Ok(creator)
            })
        })
    }

    /// A creator's videos, newest first.
    pub fn creator_videos(
        &self,
        site: &str,
        id: String,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        self.kept(site, Question::CreatorVideos(id.clone()), cursor.clone(), || {
            self.call(site, |site| async move { site.creator_videos(id, cursor).await })
        })
    }

    /// Comments on a video. [`Comments`](crate::Comments) puts the pages together.
    pub fn comments(
        &self,
        site: &str,
        video: String,
        cursor: Option<String>,
    ) -> Answer<'static, CommentPage> {
        self.kept(site, Question::Comments(video.clone()), cursor.clone(), || {
            self.call(site, |site| async move { site.comments(video, cursor).await })
        })
    }

    /// Downloads the picture of a creator, or another one that a site named. For videos, use
    /// [`thumbnail`](Self::thumbnail).
    pub fn image(&self, site: &str, url: String) -> Answer<'static, Vec<u8>, RequestError> {
        match self.media_site(site) {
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
                    let url = core.new_thumbnail(&site, item.id.clone()).await;
                    core.image(&site, url.ok_or(RequestError::Status(404))?).await?
                }
                result => result?,
            };
            log_problem(library.save_picture(&site, &item.id, &picture));
            Ok(picture)
        })
    }

    /// Asks a site for a video only because of its picture.
    async fn new_thumbnail(&self, site: &str, id: String) -> Option<String> {
        // A list can have many of these, so one at a time, and not while the site refuses us.
        let _one = self.0.looking_up.lock().await;
        if self.has_break(site) {
            return None;
        }
        let plugin = self.site(site)?;
        let video = if plugin.info().features.contains(Features::NEEDS_ACCOUNT) {
            self.video(site, id).await.ok()?
        } else {
            // Without the login. The site could count it as watched, and base recommendations on it.
            let video = plugin.video(id.clone()).await;
            self.note(site, &video);
            let video = video.ok()?;
            // Not if it failed, because the account may be allowed to see it.
            log_problem(self.library().looked_up(site, &id, Ok(&video)));
            video
        };
        video.item.thumbnail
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

    /// For what someone opened.
    pub(crate) fn call<T, F>(
        &self,
        site: &str,
        call: impl FnOnce(Arc<dyn Site>) -> F,
    ) -> Answer<'static, T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallError>> + Send + 'static,
    {
        self.opened(site);
        self.ask(site, call)
    }

    /// Uses someone's login, if there is one.
    pub(crate) fn ask<T, F>(
        &self,
        site: &str,
        call: impl FnOnce(Arc<dyn Site>) -> F,
    ) -> Answer<'static, T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallError>> + Send + 'static,
    {
        let answer: Answer<'static, T> = match (self.site(site), self.login(site)) {
            (None, _) => return Box::pin(async { Err(CallError::NoPlugin) }),
            (Some(_), Some(login)) => login.call(call),
            (Some(site), None) if site.info().features.contains(Features::NEEDS_ACCOUNT) => {
                return Box::pin(async { Err(CallError::LoggedOut) });
            }
            (Some(site), None) => Box::pin(call(site)),
        };
        let (core, site) = (self.clone(), site.to_owned());
        Box::pin(async move {
            let result = answer.await;
            core.note(&site, &result);
            result
        })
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

#[cfg(test)]
mod tests;
