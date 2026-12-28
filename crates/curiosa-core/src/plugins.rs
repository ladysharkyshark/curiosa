//! Installing plugins from repos, and exchanging them while the app runs. The rules are in
//! `docs/plugin-repos.md`.

mod check;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use futures_util::future::join_all;
use tokio::sync::watch;

use crate::core::log_problem;
use crate::library::{FileRow, InstalledRow, create_folder};
use crate::repo::{API, OWN_REPO, file_name};
use crate::types::{Codec, Info, RequestError, Timestamp};
use crate::{
    AddressError, Answer, Core, Fetch, IndexError, IndexPlugin, Library, LibraryError, LoadError,
    Plugin, PluginError, Runtime, Site,
};

/// Everything about plugins that an app shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plugins {
    /// The ones that are there, by ID.
    pub installed: Vec<InstalledPlugin>,
    /// What the repos have beyond that.
    pub offered: Vec<OfferedPlugin>,
    /// In the order in which they were added.
    pub repos: Vec<PluginRepo>,
    /// Whether the repos are being checked right now.
    pub checking: bool,
}

/// A plugin that is there.
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledPlugin {
    /// The ID of the site.
    pub id: String,
    /// What the site is called.
    pub name: String,
    /// The version that is used, or the installed one if none works.
    pub version: u32,
    /// Where the version that is used is from.
    pub source: PluginSource,
    /// Whether it can be used. If not, it is for another version of the app or damaged, and there is no
    /// such site until it gets an update.
    pub works: bool,
    /// The version that [`Core::go_back`] changes to, if there is one.
    pub earlier: Option<u32>,
    /// The version that someone left by going back. A newer one installs by itself again.
    pub skipped: Option<u32>,
    /// Whether [`Core::remove_plugin`] works.
    pub can_remove: bool,
    /// An update that wants to contact new hosts, so that someone has to agree to it.
    pub waiting: Option<WaitingUpdate>,
    /// Why the last update could not be installed, in words.
    pub problem: Option<String>,
}

/// Where a plugin is from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginSource {
    /// It came with the app.
    App,
    /// The repo with this address, which can be gone from the list.
    Repo(String),
    /// Someone's own file, which has no signature.
    OwnFile,
}

/// An update that someone has to agree to, with [`Core::update_plugin`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingUpdate {
    /// The version that waits.
    pub version: u32,
    /// Where it wants to connect that the present one doesn't. These get the login of the site.
    pub new_site_hosts: Vec<String>,
    /// Where it wants to get pictures and videos from that the present one doesn't.
    pub new_media_hosts: Vec<String>,
}

/// A plugin that a repo has and that is not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedPlugin {
    /// The address of the repo.
    pub repo: String,
    /// The ID of the site.
    pub id: String,
    /// What the repo calls the site.
    pub name: String,
    /// The public key of the author, as the repo shows it.
    pub key: String,
    /// The version to install, or `None` if there is none for this version of the app.
    pub version: Option<u32>,
    /// Why it can't be installed, if it can't.
    pub blocked: Option<Blocked>,
}

/// Why a plugin can't be installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// There is a plugin with the same ID by someone else.
    OtherAuthor,
    /// It is one of our own plugins by its ID or repo, but not signed with our key.
    NotOurs,
    /// Someone has a file of their own with this ID.
    OwnFile,
}

/// A repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginRepo {
    /// Its address, which also names it in the functions of [`Core`].
    pub address: String,
    /// What it calls itself, once it was read.
    pub name: Option<String>,
    /// Whether it is ours.
    pub ours: bool,
    /// When it was last checked, also if that failed.
    pub checked: Option<Timestamp>,
    /// Why the last check failed, in words.
    pub problem: Option<String>,
    /// How many plugins it has.
    pub plugins: usize,
}

/// A plugin that was downloaded and checked, but not installed. See [`Core::prepare_plugin`].
#[derive(Clone)]
pub struct PreparedPlugin {
    plugin: Plugin,
    repo: String,
    key: String,
    wasm: Arc<Vec<u8>>,
    signature: Arc<str>,
}

impl std::fmt::Debug for PreparedPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let info = self.info();
        write!(f, "PreparedPlugin({} {})", info.id, info.version)
    }
}

impl PreparedPlugin {
    /// What it says about itself, with the version and all hosts.
    pub fn info(&self) -> &Info {
        self.plugin.info()
    }

    /// The address of the repo that it is from.
    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// The public key that it is signed with.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// Why something with repos or plugins did not work. [`words::repo_error`] explains it.
///
/// [`words::repo_error`]: crate::words::repo_error
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RepoError {
    /// What someone pasted is not the address of a repo.
    #[error(transparent)]
    Address(#[from] AddressError),
    /// The repo is in the list already.
    #[error("this repo is there already")]
    Known,
    /// The repo could not be reached.
    #[error("could not reach the repo: {0}")]
    Request(#[from] RequestError),
    /// The index of the repo can't be used.
    #[error(transparent)]
    Index(#[from] IndexError),
    /// The repo doesn't have this plugin, or not for this version of the app.
    #[error("the repo has no such plugin for this version of the app")]
    NotOffered,
    /// See [`OfferedPlugin::blocked`].
    #[error("another plugin has this ID")]
    Blocked(Blocked),
    /// A version below the highest one that was installed. Only someone who goes back gets one.
    #[error("version {0} was installed before, and this is an older one")]
    Older(u32),
    /// The plugin was refused.
    #[error(transparent)]
    Plugin(#[from] PluginError),
    /// It can only be turned off.
    #[error("this plugin comes with the app")]
    ComesWithApp,
    /// There is no such plugin, or it isn't from a repo.
    #[error("this plugin is not installed")]
    NotInstalled,
    /// There is no earlier version to go back to.
    #[error("there is no earlier version")]
    NoEarlier,
    /// There is no such update any more. There can be a newer one.
    #[error("this update is not waiting any more")]
    NotWaiting,
    /// The files could not be written.
    #[error("could not save the plugin: {0}")]
    File(#[from] std::io::Error),
    /// The library has a problem.
    #[error(transparent)]
    Library(#[from] LibraryError),
    /// The app has no folder for plugins from repos.
    #[error("this app can't install plugins")]
    Unavailable,
}

/// Where [`Core::load`] finds everything. Tests can replace what a real app leaves out.
#[derive(Clone, Default)]
pub struct Setup {
    /// The folder with the plugins that come with the app.
    pub bundled: Option<PathBuf>,
    /// The folder with someone's own plugins, which are used first. They need no signature.
    pub own: Option<PathBuf>,
    /// Where plugins from repos are kept, next to the library. Without it, none can be installed.
    pub installed: Option<PathBuf>,
    /// Codecs that this device has no fast decoder for. Streams with others come first.
    pub slow_codecs: Vec<Codec>,
    /// How to run plugins, if not in the usual way. For example, it can keep compiled ones on the disk.
    pub wasmtime: Option<wasmtime::Config>,
    /// For tests: the key of our own plugins, instead of [`OWN_KEY`](crate::OWN_KEY).
    pub key: Option<String>,
    /// For tests: answers all requests, instead of a [`Browser`](crate::Browser).
    pub fetch: Option<Arc<dyn Fetch>>,
    /// For tests: more sites that come with the app.
    pub sites: Vec<Arc<dyn Site>>,
}

/// Tells when plugins or repos change. See [`Core::plugin_changes`].
#[derive(Clone, Debug)]
pub struct PluginChanges(watch::Receiver<()>);

impl PluginChanges {
    /// Waits for the next change. Changes during the time between two calls count as one.
    pub async fn next(&mut self) {
        // The sender lives as long as the core. If that is gone, nothing changes any more.
        if self.0.changed().await.is_err() {
            std::future::pending().await
        }
    }
}

/// A plugin that is used.
#[derive(Clone)]
struct Active {
    site: Arc<dyn Site>,
    source: PluginSource,
}

type Sites = HashMap<String, Arc<dyn Site>>;

/// The sites, and what it takes to exchange them.
pub(crate) struct Loaded {
    /// By ID. Everything else here stays as it is.
    active: RwLock<Vec<Active>>,
    bundled: Sites,
    own: Sites,
    pub(crate) failed: Vec<(PathBuf, PluginError)>,
    host: Option<Host>,
    /// The public key of our own plugins.
    key: Option<String>,
    changed: watch::Sender<()>,
    /// For whatever changes a plugin.
    busy: tokio::sync::Mutex<()>,
    /// For the check of all repos.
    check: tokio::sync::Mutex<()>,
    checking: AtomicBool,
    /// Whether an installed plugin can't be used, so that an update can't wait until tomorrow.
    broken: AtomicBool,
}

/// What it takes to load a plugin.
struct Host {
    runtime: Runtime,
    fetch: Arc<dyn Fetch>,
    folder: Option<PathBuf>,
}

impl Host {
    /// Loads an installed file, and checks it again, because it can be damaged.
    async fn read(&self, plugin: &InstalledRow, version: u32) -> Result<PreparedPlugin, RepoError> {
        let folder = self.folder.as_ref().ok_or(RepoError::Unavailable)?;
        let file = file_name(&plugin.site, version).ok_or(RepoError::NotInstalled)?;
        let wasm = std::fs::read(folder.join(&file))?;
        let signature = std::fs::read_to_string(folder.join(file + SIGNATURE))?;
        self.verify(&plugin.site, version, &plugin.key, &plugin.repo, wasm, signature).await
    }

    async fn verify(
        &self,
        id: &str,
        version: u32,
        key: &str,
        repo: &str,
        wasm: Vec<u8>,
        signature: String,
    ) -> Result<PreparedPlugin, RepoError> {
        let (fetch, copy) = (self.fetch.clone(), wasm.clone());
        let plugin = self.runtime.load_signed(copy, &signature, key, id, version, fetch).await?;
        Ok(PreparedPlugin {
            plugin,
            repo: repo.into(),
            key: key.into(),
            wasm: Arc::new(wasm),
            signature: signature.into(),
        })
    }
}

const SIGNATURE: &str = ".minisig";

/// A version of a plugin that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Candidate {
    version: u32,
    /// Whether it is the one that came with the app.
    bundled: bool,
}

/// The versions that can be used, the best one first. The others are for when that is damaged.
fn candidates(row: Option<&InstalledRow>, bundled: Option<u32>) -> Vec<Candidate> {
    let files = row.into_iter().flat_map(|row| &row.files);
    let files = files.filter(|file| file.api == API && !file.waiting);
    let files = files.map(|file| Candidate { version: file.version, bundled: false });
    let bundled = bundled.map(|version| Candidate { version, bundled: true });
    let mut all: Vec<_> = files.chain(bundled).collect();
    let (skipped, went_back) = row.map_or((None, None), |row| (row.skipped, row.went_back));
    all.sort_by_key(|candidate| {
        let class = match skipped {
            Some(skipped) if candidate.version > skipped => 0,
            Some(_) if Some(candidate.version) == went_back => 1,
            Some(skipped) if candidate.version == skipped => 3,
            Some(_) => 2,
            None => 0,
        };
        (class, std::cmp::Reverse(candidate.version), !candidate.bundled)
    });
    all
}

fn plugins_in(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|extension| extension == "wasm"))
        .collect();
    files.sort();
    files
}

impl Loaded {
    /// Only these sites, and nothing can be installed.
    pub fn only(sites: Vec<Arc<dyn Site>>) -> Self {
        let bundled: Sites = sites.into_iter().map(|site| (site.info().id.clone(), site)).collect();
        let source = PluginSource::App;
        let active =
            bundled.values().map(|site| Active { site: site.clone(), source: source.clone() });
        let mut active: Vec<_> = active.collect();
        active.sort_by(|a, b| a.site.info().id.cmp(&b.site.info().id));
        Self {
            active: RwLock::new(active),
            bundled,
            own: Sites::new(),
            failed: vec![],
            host: None,
            key: None,
            changed: watch::Sender::new(()),
            busy: tokio::sync::Mutex::default(),
            check: tokio::sync::Mutex::default(),
            checking: AtomicBool::new(false),
            broken: AtomicBool::new(false),
        }
    }

    pub async fn load(
        setup: Setup,
        runtime: Runtime,
        fetch: Arc<dyn Fetch>,
        library: &Library,
    ) -> Self {
        let Setup { bundled, own, installed, key, sites, .. } = setup;
        let host = Host { runtime, fetch, folder: installed };
        let mut loaded = Self::only(sites);
        loaded.key = key;
        let read = async |folder: Option<PathBuf>| {
            let files = folder.iter().flat_map(|folder| plugins_in(folder));
            join_all(files.map(async |file| {
                let plugin = match std::fs::read(&file) {
                    Ok(wasm) => host.runtime.load(wasm, host.fetch.clone()).await,
                    Err(error) => Err(LoadError::File(error)),
                };
                (file, plugin.map_err(PluginError::from))
            }))
            .await
        };
        let (bundled, own) = tokio::join!(read(bundled), read(own));
        for (plugins, sites) in [(bundled, &mut loaded.bundled), (own, &mut loaded.own)] {
            for (file, plugin) in plugins {
                match plugin {
                    Ok(plugin) => {
                        sites.insert(plugin.info().id.clone(), Arc::new(plugin));
                    }
                    Err(error) => {
                        log::error!("{}: {error}", file.display());
                        loaded.failed.push((file, error));
                    }
                }
            }
        }
        loaded.host = Some(host);
        loaded.read_installed(library).await;
        loaded
    }

    /// Chooses the version of every plugin.
    async fn read_installed(&mut self, library: &Library) {
        let mut rows = library.installed().unwrap_or_else(|error| {
            log::error!("could not read which plugins are installed: {error}");
            vec![]
        });
        rows.retain(|row| {
            // This is from someone else, or from before we had a new key.
            let not_ours =
                self.bundled.contains_key(&row.site) && self.key.as_ref() != Some(&row.key);
            // This was only about one that came with the app, and no longer does.
            let nothing =
                !self.bundled.contains_key(&row.site) && row.files.iter().all(|f| f.waiting);
            if not_ours || nothing {
                log::warn!("{}: forgets a plugin that isn't used any more", row.site);
                log_problem(library.remove_plugin_row(&row.site));
            }
            !not_ours && !nothing
        });
        self.delete_unknown(&rows);

        let rows: HashMap<_, _> = rows.into_iter().map(|row| (row.site.clone(), row)).collect();
        let mut ids: Vec<_> =
            self.bundled.keys().chain(self.own.keys()).chain(rows.keys()).collect();
        ids.sort();
        ids.dedup();
        let active = join_all(ids.into_iter().map(|id| self.choose(id, rows.get(id)))).await;
        let mut failed = Vec::new();
        self.active = RwLock::new(
            active
                .into_iter()
                .filter_map(|(active, problems)| {
                    failed.extend(problems);
                    active
                })
                .collect(),
        );
        self.failed.extend(failed);
        for row in rows.values() {
            let newest = row.files.iter().filter(|file| !file.waiting).max_by_key(|f| f.version);
            if newest.is_some_and(|file| file.api != API) {
                self.broken.store(true, Relaxed);
            }
        }
    }

    /// The version of a plugin to use, and the files that are damaged.
    async fn choose(
        &self,
        id: &str,
        row: Option<&InstalledRow>,
    ) -> (Option<Active>, Vec<(PathBuf, PluginError)>) {
        let mut failed = Vec::new();
        if let Some(site) = self.own.get(id) {
            return (Some(Active { site: site.clone(), source: PluginSource::OwnFile }), failed);
        }
        let bundled = self.bundled.get(id);
        for candidate in candidates(row, bundled.map(|site| site.info().version)) {
            if candidate.bundled {
                let site = bundled.cloned();
                return (site.map(|site| Active { site, source: PluginSource::App }), failed);
            }
            let (Some(row), Some(host)) = (row, &self.host) else { continue };
            let error = match host.read(row, candidate.version).await {
                Ok(plugin) => return (Some(plugin.active()), failed),
                Err(RepoError::Plugin(error)) => error,
                Err(RepoError::File(error)) => LoadError::File(error).into(),
                // Without a folder.
                Err(_) => continue,
            };
            log::error!("{id} {}: {error}", candidate.version);
            self.broken.store(true, Relaxed);
            let folder = host.folder.clone().unwrap_or_default();
            let file = file_name(id, candidate.version).unwrap_or_default();
            failed.push((folder.join(file), error));
        }
        (None, failed)
    }

    /// Deletes files that a crash or another problem left behind.
    fn delete_unknown(&self, rows: &[InstalledRow]) {
        let Some(folder) = self.host.as_ref().and_then(|host| host.folder.as_ref()) else { return };
        let known: Vec<_> = rows
            .iter()
            .flat_map(|row| row.files.iter().filter_map(|f| file_name(&row.site, f.version)))
            .collect();
        for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if known
                .iter()
                .any(|known| name == *known || name.strip_suffix(SIGNATURE) == Some(known))
            {
                continue;
            }
            // Another window can be installing something right now.
            let age = file.metadata().and_then(|data| data.modified()).ok();
            let age = age.and_then(|time| SystemTime::now().duration_since(time).ok());
            if age.is_some_and(|age| age > Duration::from_secs(60 * 60)) {
                log_file(std::fs::remove_file(file.path()));
            }
        }
    }

    fn active(&self) -> Vec<Active> {
        self.active.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn active_plugin(&self, id: &str) -> Option<Active> {
        self.active().into_iter().find(|active| active.site.info().id == id)
    }

    /// Replaces a plugin, adds it, or takes it away. Calls that run keep the old one.
    fn exchange(&self, id: &str, new: Option<Active>) {
        let mut active = self.active.write().unwrap_or_else(PoisonError::into_inner);
        active.retain(|active| active.site.info().id != id);
        active.extend(new);
        active.sort_by(|a, b| a.site.info().id.cmp(&b.site.info().id));
    }

    pub fn sites(&self) -> Vec<Arc<dyn Site>> {
        self.active().into_iter().map(|active| active.site).collect()
    }

    /// Who may sign the plugin with this ID, if that isn't open.
    fn author(&self, id: &str, row: Option<&InstalledRow>, repo: &str) -> Author {
        if self.bundled.contains_key(id) || repo == OWN_REPO {
            return Author::Us;
        }
        row.map_or(Author::Anyone, |row| Author::Only(row.key.clone()))
    }

    /// Whether the rules allow a plugin with this ID and key.
    fn check_author(
        &self,
        id: &str,
        key: &str,
        row: Option<&InstalledRow>,
        repo: &str,
    ) -> Result<(), Blocked> {
        match self.author(id, row, repo) {
            Author::Us if self.key.as_deref() != Some(key) => Err(Blocked::NotOurs),
            Author::Only(only) if only != key => Err(Blocked::OtherAuthor),
            // Our repo can have a plugin that someone else had first.
            Author::Us if row.is_some_and(|row| row.key != key) => Err(Blocked::OtherAuthor),
            // An own file has the login of its site.
            _ if row.is_none() && !self.bundled.contains_key(id) && self.own.contains_key(id) => {
                Err(Blocked::OwnFile)
            }
            _ => Ok(()),
        }
    }

    /// The version that is used, apart from someone's own file, and the hosts that someone agreed to
    /// with it.
    fn present(&self, id: &str, row: Option<&InstalledRow>) -> (Option<u32>, Hosts) {
        let from = |info: &Info| {
            (
                Some(info.version),
                Hosts { site: info.site_hosts.clone(), media: info.media_hosts.clone() },
            )
        };
        let bundled = self.bundled.get(id);
        let active = self.active_plugin(id).filter(|a| a.source != PluginSource::OwnFile);
        let (version, mut hosts) = match active {
            Some(active) => from(active.site.info()),
            None => match candidates(row, bundled.map(|site| site.info().version)).first() {
                Some(Candidate { bundled: true, .. }) => {
                    bundled.map_or_else(Default::default, |site| from(site.info()))
                }
                Some(Candidate { version, .. }) if self.own.contains_key(id) => {
                    let file = row.and_then(|row| row.files.iter().find(|f| f.version == *version));
                    (Some(*version), file.map(Hosts::of).unwrap_or_default())
                }
                // None of them works.
                _ => (None, Hosts::default()),
            },
        };
        // It was used until the app changed or it was damaged.
        let files = row.into_iter().flat_map(|row| &row.files).filter(|file| !file.waiting);
        if let Some(newest) = files.max_by_key(|file| file.version)
            && (newest.api != API
                || version.is_none_or(|version| version < newest.version)
                    && row.is_some_and(|row| row.skipped.is_none()))
        {
            let Hosts { site, media } = Hosts::of(newest);
            hosts.site.extend(site);
            hosts.media.extend(media);
        }
        (version, hosts)
    }

    pub(crate) fn changed(&self) {
        self.changed.send_replace(());
    }
}

enum Author {
    Us,
    Only(String),
    Anyone,
}

/// Where a plugin may connect.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hosts {
    site: Vec<String>,
    media: Vec<String>,
}

impl Hosts {
    fn of(file: &FileRow) -> Self {
        Self { site: file.site_hosts.clone(), media: file.media_hosts.clone() }
    }

    /// What is in the others and not in these.
    fn new_in(&self, site: &[String], media: &[String]) -> Self {
        let new_site = site.iter().filter(|host| !self.site.contains(host));
        // Pictures may come from the site too.
        let known = |host: &&String| self.site.contains(host) || self.media.contains(host);
        let new_media = media.iter().filter(|host| !known(host));
        Self { site: new_site.cloned().collect(), media: new_media.cloned().collect() }
    }

    fn is_empty(&self) -> bool {
        self.site.is_empty() && self.media.is_empty()
    }
}

impl PreparedPlugin {
    fn active(&self) -> Active {
        Active {
            site: Arc::new(self.plugin.clone()),
            source: PluginSource::Repo(self.repo.clone()),
        }
    }

    fn row(&self, waiting: bool) -> FileRow {
        let Info { version, site_hosts, media_hosts, .. } = self.info().clone();
        FileRow { version, api: API.into(), site_hosts, media_hosts, waiting }
    }

    /// Writes both files, so that they are either there completely or not at all.
    fn save(&self, folder: &Path) -> Result<(), RepoError> {
        let info = self.info();
        let name = file_name(&info.id, info.version).ok_or(RepoError::NotInstalled)?;
        create_folder(folder)?;
        for (name, bytes) in
            [(format!("{name}{SIGNATURE}"), self.signature.as_bytes()), (name, &self.wasm)]
        {
            let unfinished = folder.join(format!(".{name}.part"));
            let mut file = std::fs::File::create(&unfinished)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            std::fs::rename(unfinished, folder.join(name))?;
        }
        Ok(())
    }
}

fn delete_files(folder: &Path, id: &str, versions: impl IntoIterator<Item = u32>) {
    for name in versions.into_iter().filter_map(|version| file_name(id, version)) {
        log_file(std::fs::remove_file(folder.join(format!("{name}{SIGNATURE}"))));
        log_file(std::fs::remove_file(folder.join(name)));
    }
}

fn log_file(result: std::io::Result<()>) {
    if let Err(error) = result
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!("could not delete an old plugin: {error}");
    }
}

impl Core {
    /// Everything about plugins and repos that an app shows. Cheap enough to call after every
    /// [change](Self::plugin_changes).
    pub fn plugins(&self) -> Result<Plugins, LibraryError> {
        let loaded = &self.0.loaded;
        let (rows, repos) = (self.library().installed()?, self.library().repos()?);
        let row_of = |id: &str| rows.iter().find(|row| row.site == id);
        let mut installed = Vec::new();
        for Active { site, source } in loaded.active() {
            let info = site.info();
            let row = row_of(&info.id);
            let bundled = loaded.bundled.get(&info.id).map(|site| site.info().version);
            // The own file stays in use, whatever happens to the others.
            let others = source != PluginSource::OwnFile;
            let earlier = candidates(row, bundled).into_iter().map(|candidate| candidate.version);
            let earlier = earlier.filter(|version| others && *version < info.version).max();
            installed.push(InstalledPlugin {
                id: info.id.clone(),
                name: info.name.clone(),
                version: info.version,
                works: true,
                earlier,
                can_remove: matches!(source, PluginSource::Repo(_)) && bundled.is_none(),
                skipped: row.and_then(|row| row.skipped),
                waiting: row.and_then(|row| loaded.waiting(row)),
                problem: row.and_then(|row| row.problem.clone()),
                source,
            });
        }
        for row in &rows {
            if installed.iter().any(|plugin| plugin.id == row.site) {
                continue;
            }
            let files = row.files.iter().filter(|file| !file.waiting);
            installed.push(InstalledPlugin {
                id: row.site.clone(),
                name: row.name.clone(),
                version: files.map(|file| file.version).max().unwrap_or(row.highest),
                source: PluginSource::Repo(row.repo.clone()),
                works: false,
                earlier: None,
                skipped: row.skipped,
                can_remove: true,
                waiting: loaded.waiting(row),
                problem: row.problem.clone(),
            });
        }
        installed.sort_by(|a, b| a.id.cmp(&b.id));

        let mut offered = Vec::new();
        for repo in &repos {
            for plugin in repo.contents.iter().flat_map(|index| &index.plugins) {
                let row = row_of(&plugin.id);
                let IndexPlugin { id, name, key, .. } = plugin.clone();
                let blocked = loaded.check_author(&id, &key, row, &repo.address).err();
                let there = row.is_some() || loaded.bundled.contains_key(&id);
                // A wrong key in our own repo is a problem of the installed plugin, not another offer.
                let is_ours = repo.address == OWN_REPO && blocked == Some(Blocked::NotOurs);
                if there && (blocked.is_none() || is_ours) {
                    continue;
                }
                let version = plugin.newest(API).map(|release| release.version);
                offered.push(OfferedPlugin {
                    repo: repo.address.clone(),
                    id,
                    name,
                    key,
                    version,
                    blocked,
                });
            }
        }
        let repos = repos.into_iter().map(|repo| PluginRepo {
            ours: repo.address == OWN_REPO,
            address: repo.address,
            plugins: repo.contents.as_ref().map_or(0, |index| index.plugins.len()),
            name: repo.contents.map(|index| index.name),
            checked: repo.checked.and_then(|time| u64::try_from(time / 1000).ok()),
            problem: repo.problem,
        });
        let checking = loaded.checking.load(Relaxed);
        Ok(Plugins { installed, offered, repos: repos.collect(), checking })
    }

    /// Tells an app when to ask for the [`plugins`](Self::plugins) and the [`sites`](Self::sites)
    /// again. They can also change by themselves, after an update.
    pub fn plugin_changes(&self) -> PluginChanges {
        PluginChanges(self.0.loaded.changed.subscribe())
    }

    /// Installs a plugin, after someone has seen its hosts and its key. It is used right away.
    ///
    /// This is exactly the file that [`prepare_plugin`](Self::prepare_plugin) has checked. For a site
    /// that has a plugin already, this is an update.
    pub fn install_plugin(&self, plugin: PreparedPlugin) -> Answer<'static, (), RepoError> {
        let core = self.clone();
        Box::pin(async move {
            let _busy = core.0.loaded.busy.lock().await;
            core.put(&plugin)
        })
    }

    /// Installs an update that [waits](InstalledPlugin::waiting), because someone agreed to its new
    /// hosts. Fails if it isn't this version any more.
    pub fn update_plugin(&self, id: &str, version: u32) -> Answer<'static, (), RepoError> {
        let (core, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let loaded = &core.0.loaded;
            let _busy = loaded.busy.lock().await;
            let row = core.library().installed_plugin(&id)?.ok_or(RepoError::NotWaiting)?;
            let waits = |file: &FileRow| file.waiting && file.version == version && file.api == API;
            if !row.files.iter().any(waits) {
                return Err(RepoError::NotWaiting);
            }
            let host = loaded.host.as_ref().ok_or(RepoError::Unavailable)?;
            core.put(&host.read(&row, version).await?)
        })
    }

    /// Goes back to the version before, for when an update doesn't work. The version that is left
    /// stays away, and a newer one installs by itself again.
    pub fn go_back(&self, id: &str) -> Answer<'static, (), RepoError> {
        let (core, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let loaded = &core.0.loaded;
            let _busy = loaded.busy.lock().await;
            let mut row = core.library().installed_plugin(&id)?.ok_or(RepoError::NoEarlier)?;
            let active = loaded.active_plugin(&id).ok_or(RepoError::NoEarlier)?;
            if active.source == PluginSource::OwnFile {
                return Err(RepoError::NoEarlier);
            }
            let now = active.site.info().version;
            let bundled = loaded.bundled.get(&id);
            let earlier = candidates(Some(&row), bundled.map(|site| site.info().version));
            let earlier = earlier.into_iter().filter(|candidate| candidate.version < now);
            let earlier = earlier.max_by_key(|candidate| (candidate.version, candidate.bundled));
            let earlier = earlier.ok_or(RepoError::NoEarlier)?;
            let new = match (bundled, &loaded.host) {
                (Some(site), _) if earlier.bundled => {
                    Active { site: site.clone(), source: PluginSource::App }
                }
                (_, Some(host)) => host.read(&row, earlier.version).await?.active(),
                _ => return Err(RepoError::Unavailable),
            };
            row.went_back = Some(earlier.version);
            row.skipped = row.skipped.max(Some(now));
            core.library().put_plugin(&row, false)?;
            loaded.exchange(&id, Some(new));
            loaded.changed();
            Ok(())
        })
    }

    /// Removes a plugin from a repo, and the login for its site. History, subscriptions and playlists
    /// stay. One that comes with the app can only be turned off in the settings.
    pub fn remove_plugin(&self, id: &str) -> Answer<'static, (), RepoError> {
        let (core, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let loaded = &core.0.loaded;
            let _busy = loaded.busy.lock().await;
            if loaded.bundled.contains_key(&id) {
                return Err(RepoError::ComesWithApp);
            }
            let row = core.library().installed_plugin(&id)?.ok_or(RepoError::NotInstalled)?;
            core.library().remove_plugin_row(&id)?;
            log::info!("{id}: removed its plugin");
            let own = loaded.own.get(&id).cloned();
            loaded.exchange(&id, own.map(|site| Active { site, source: PluginSource::OwnFile }));
            log_problem(core.library().change_settings(|settings| {
                settings.sites_off.retain(|off| *off != id);
            }));
            if let Some(folder) = loaded.host.as_ref().and_then(|host| host.folder.as_ref()) {
                delete_files(folder, &id, row.files.iter().map(|file| file.version));
            }
            loaded.changed();
            Ok(())
        })
    }

    /// Installs a checked plugin if the rules allow it. Whoever calls this has `busy`.
    ///
    /// The files are complete before the library knows of them, and the old ones are deleted last. So
    /// a crash always leaves something that works.
    fn put(&self, plugin: &PreparedPlugin) -> Result<(), RepoError> {
        let (loaded, info) = (&self.0.loaded, plugin.info());
        let host = loaded.host.as_ref();
        let folder = host.and_then(|host| host.folder.as_ref()).ok_or(RepoError::Unavailable)?;
        let mut row = self.0.allowed(plugin)?;
        plugin.save(folder)?;

        // Only the one that was in use stays, to go back to.
        let present = match loaded.active_plugin(&info.id) {
            Some(Active { site, source: PluginSource::Repo(_) }) => Some(site.info().version),
            // With an own file, nobody can tell. So this is the one that would be used.
            _ => candidates(row.as_ref(), None).first().map(|candidate| candidate.version),
        };
        let new = row.is_none() && !loaded.bundled.contains_key(&info.id);
        let old = row.as_mut().map(|row| std::mem::take(&mut row.files)).unwrap_or_default();
        let (mut files, rest): (Vec<_>, Vec<_>) = old.into_iter().partition(|file| {
            !file.waiting && Some(file.version) == present && file.version != info.version
        });
        files.push(plugin.row(false));
        let highest = row.as_ref().map_or(0, |row| row.highest).max(info.version);
        let row = InstalledRow {
            site: info.id.clone(),
            name: info.name.clone(),
            key: plugin.key.clone(),
            repo: plugin.repo.clone(),
            highest,
            went_back: None,
            skipped: None,
            problem: None,
            files,
        };
        self.library().put_plugin(&row, new)?;
        if !loaded.own.contains_key(&info.id) {
            loaded.exchange(&info.id, Some(plugin.active()));
        }
        let rest = rest.iter().map(|file| file.version);
        delete_files(folder, &info.id, rest.filter(|version| *version != info.version));
        log::info!("{}: installed version {}", info.id, info.version);
        loaded.changed();
        Ok(())
    }
}

impl crate::core::Inner {
    /// Whether the rules allow to install a plugin. Returns what is known of it so far.
    fn allowed(&self, plugin: &PreparedPlugin) -> Result<Option<InstalledRow>, RepoError> {
        let info = plugin.info();
        let row = self.library.installed_plugin(&info.id)?;
        self.loaded
            .check_author(&info.id, &plugin.key, row.as_ref(), &plugin.repo)
            .map_err(RepoError::Blocked)?;
        let bundled = self.loaded.bundled.get(&info.id).map(|site| site.info().version);
        let highest = row.as_ref().map(|row| row.highest).max(bundled).unwrap_or(0);
        // The highest one again repairs a damaged file.
        if info.version < highest { Err(RepoError::Older(highest)) } else { Ok(row) }
    }
}

impl Loaded {
    fn waiting(&self, row: &InstalledRow) -> Option<WaitingUpdate> {
        let file = row.files.iter().find(|file| file.waiting && file.api == API)?;
        let (_, present) = self.present(&row.site, Some(row));
        let Hosts { site, media } = present.new_in(&file.site_hosts, &file.media_hosts);
        let version = file.version;
        Some(WaitingUpdate { version, new_site_hosts: site, new_media_hosts: media })
    }
}

#[cfg(test)]
mod tests;
