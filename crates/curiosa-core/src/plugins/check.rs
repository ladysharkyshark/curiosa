//! Asking the repos for plugins and updates.

use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use url::Url;

use super::{Host, Loaded, PluginSource, PreparedPlugin, RepoError, SIGNATURE};
use crate::core::log_problem;
use crate::http::Request;
use crate::library::{InstalledRow, RepoRow};
use crate::repo::{API, INDEX_FILE, MAX_INDEX, MAX_PLUGIN, OWN_REPO};
use crate::types::{Method, RequestError};
use crate::{
    Answer, Blocked, Cookies, Core, Fetch, Index, IndexPlugin, LibraryError, PluginError,
    RepoAddress, words,
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// After a problem with the network.
const RETRY: Duration = Duration::from_secs(60 * 60);
/// How often to see whether a check is due. The computer can have been asleep.
const TICK: Duration = Duration::from_secs(10 * 60);
const MAX_REDIRECTS: usize = 5;
/// For an index or a signature.
const SHORT: Duration = Duration::from_secs(30);
/// For a plugin.
const LONG: Duration = Duration::from_secs(5 * 60);
/// The longest signature. The new kind has about 10 kB.
const MAX_SIGNATURE: usize = 64 << 10;

/// Gets a file, without the login of any site.
async fn get(
    fetch: &dyn Fetch,
    mut url: Url,
    max: usize,
    time: Duration,
) -> Result<Vec<u8>, RequestError> {
    let answer = async {
        for _ in 0..=MAX_REDIRECTS {
            if url.scheme() != "https" {
                return Err(RequestError::NotAllowed(
                    "a redirect to an address without HTTPS".into(),
                ));
            }
            let request = Request {
                method: Method::Get,
                url: url.clone(),
                headers: vec![],
                body: vec![],
                cookies: Cookies::default(),
            };
            let response = fetch.fetch(request).await?;
            match (response.status, response.header("location")) {
                (301 | 302 | 303 | 307 | 308, Some(location)) => {
                    let next = url.join(location);
                    url = next.map_err(|_| RequestError::NotAllowed("a broken redirect".into()))?;
                }
                (200, _) => return response.body.read(max).await,
                (status, _) => return Err(RequestError::Status(status)),
            }
        }
        Err(RequestError::Network("too many redirects".into()))
    };
    tokio::time::timeout(time, answer).await.unwrap_or(Err(RequestError::TimedOut))
}

/// Whether it could work again soon.
fn may_pass(error: &RepoError) -> bool {
    use RequestError::{Network, Status, TimedOut};
    matches!(error, RepoError::Request(Network(_) | TimedOut | Status(429 | 500..)))
}

impl Host {
    async fn index(&self, address: &RepoAddress) -> Result<Index, RepoError> {
        let json = get(&*self.fetch, address.index(), MAX_INDEX, SHORT).await?;
        Ok(Index::parse(&json)?)
    }

    /// Downloads a plugin and checks everything about it that needs no other plugin.
    async fn download(
        &self,
        address: &RepoAddress,
        offer: &IndexPlugin,
        version: u32,
    ) -> Result<PreparedPlugin, RepoError> {
        let url = address.plugin(&offer.id, version).ok_or(RepoError::NotOffered)?;
        let mut signature = url.clone();
        signature.set_path(&format!("{}{SIGNATURE}", url.path()));
        let signature = get(&*self.fetch, signature, MAX_SIGNATURE, SHORT).await?;
        let signature = String::from_utf8(signature).map_err(|_| PluginError::Signature)?;
        let wasm = get(&*self.fetch, url, MAX_PLUGIN, LONG).await?;
        let size = wasm.len();
        let plugin =
            self.verify(&offer.id, version, &offer.key, address.address(), wasm, signature).await?;
        log::info!("{}: version {version} is downloaded and signed, {size} bytes", offer.id);
        Ok(plugin)
    }
}

/// Says that a check runs, for as long as this exists.
struct Checking<'a>(&'a Loaded);

impl<'a> Checking<'a> {
    fn new(loaded: &'a Loaded) -> Self {
        loaded.checking.store(true, Relaxed);
        loaded.changed();
        Self(loaded)
    }
}

impl Drop for Checking<'_> {
    fn drop(&mut self) {
        self.0.checking.store(false, Relaxed);
        self.0.changed();
    }
}

impl Core {
    /// Adds a repo, if it can be read. `address` is what someone pasted: a repository on GitHub or
    /// GitLab, or the folder with the index. [`OWN_REPO`](crate::OWN_REPO) can be added again too.
    pub fn add_repo(&self, address: &str) -> Answer<'static, (), RepoError> {
        let (core, address) = (self.clone(), RepoAddress::parse(address));
        Box::pin(async move {
            let (loaded, address) = (&core.0.loaded, address?);
            let known = |core: &Self| -> Result<bool, LibraryError> {
                Ok(core.library().repos()?.iter().any(|repo| repo.address == address.address()))
            };
            if known(&core)? {
                return Err(RepoError::Known);
            }
            let host = loaded.host.as_ref().ok_or(RepoError::Unavailable)?;
            let index = host.index(&address).await?;
            if !core.library().add_repo_row(address.address())? {
                return Err(RepoError::Known);
            }
            let row = RepoRow { address: address.address().into(), ..RepoRow::default() };
            // It can have updates for plugins that are there, so the next check is due.
            core.save_check(row, Ok(index), Duration::ZERO);
            Ok(())
        })
    }

    /// Takes a repo off the list. Its plugins stay, but get no updates.
    pub fn remove_repo(&self, address: &str) -> Result<(), LibraryError> {
        self.library().remove_repo_row(address)?;
        self.0.loaded.changed();
        Ok(())
    }

    /// Downloads and checks the newest version of a plugin without installing it, so that someone can
    /// see its hosts first. Then [`install_plugin`](Self::install_plugin) installs exactly this file.
    pub fn prepare_plugin(
        &self,
        repo: &str,
        id: &str,
    ) -> Answer<'static, PreparedPlugin, RepoError> {
        let (core, repo, id) = (self.clone(), repo.to_owned(), id.to_owned());
        Box::pin(async move {
            let host = core.0.loaded.host.as_ref().ok_or(RepoError::Unavailable)?;
            let address = RepoAddress::parse(&repo)?;
            // The one that is known can be a day old.
            let index = host.index(&address).await?;
            let offer = index.plugins.iter().find(|offer| offer.id == id);
            let offer = offer.ok_or(RepoError::NotOffered)?;
            let version = offer.newest(API).ok_or(RepoError::NotOffered)?.version;
            let row = core.library().installed_plugin(&id)?;
            let author = core.0.loaded.check_author(&id, &offer.key, row.as_ref(), &repo);
            author.map_err(RepoError::Blocked)?;
            let plugin = host.download(&address, offer, version).await?;
            core.0.allowed(&plugin)?;
            Ok(plugin)
        })
    }

    /// Looks for updates in all repos now, and installs them. What went wrong is in
    /// [`plugins`](Self::plugins).
    pub fn check_plugins(&self) -> Answer<'static, (), LibraryError> {
        let core = self.clone();
        Box::pin(async move { core.check_repos(true).await })
    }

    /// Looks for updates once a day, and installs them. An app has to run this somewhere, once. It
    /// never ends, and dropping it stops it. Needs a Tokio runtime.
    pub fn run_plugin_updates(&self) -> impl Future<Output = ()> + Send + use<> {
        let core = self.clone();
        async move {
            // Otherwise a site could be missing until tomorrow after an update of the app.
            let mut all = core.0.loaded.broken.swap(false, Relaxed);
            loop {
                log_problem(core.check_repos(all).await);
                all = false;
                tokio::time::sleep(TICK).await;
            }
        }
    }

    /// Checks the repos one after the other, either all of them or those that are due.
    async fn check_repos(&self, all: bool) -> Result<(), LibraryError> {
        let loaded = &self.0.loaded;
        let Some(host) = &loaded.host else { return Ok(()) };
        if host.folder.is_none() {
            return Ok(());
        }
        let _only = loaded.check.lock().await;
        let now = self.library().now_millis();
        let longest = now + millis(DAY);
        let mut repos = self.library().repos()?;
        // The clock can have been wrong.
        repos.retain(|repo| all || repo.due <= now || repo.due > longest);
        if repos.is_empty() {
            return Ok(());
        }
        let _checking = Checking::new(loaded);
        for repo in repos {
            let result = self.check_repo(host, &repo.address).await;
            if let Err(error) = &result {
                log::warn!("{}: could not check the repo: {error}", repo.address);
            }
            let (index, again) = match result {
                Ok((index, again)) => (Ok(index), again),
                Err(error) => {
                    let again = if may_pass(&error) { RETRY } else { DAY };
                    (Err(error), again)
                }
            };
            self.save_check(repo, index, again);
        }
        Ok(())
    }

    /// Notes when a repo was checked, and with which result.
    fn save_check(&self, mut repo: RepoRow, result: Result<Index, RepoError>, again: Duration) {
        let now = self.library().now_millis();
        (repo.checked, repo.due) = (Some(now), now + millis(again));
        repo.problem = match result {
            Ok(index) => {
                repo.contents = Some(index);
                None
            }
            Err(error) => Some(words::repo_error(&repo.address, &error)),
        };
        log_problem(self.library().update_repo(&repo));
        self.0.loaded.changed();
    }

    /// Reads the index and installs the updates in it. Also returns when to look again.
    async fn check_repo(&self, host: &Host, address: &str) -> Result<(Index, Duration), RepoError> {
        let address = RepoAddress::parse(address)?;
        let index = host.index(&address).await?;
        log::debug!("{}: {} has {} plugins", address.address(), INDEX_FILE, index.plugins.len());
        let mut again = DAY;
        for offer in &index.plugins {
            match self.check_offer(host, &address, offer).await {
                Ok(()) => {}
                Err(RepoError::Library(error)) => return Err(error.into()),
                Err(error) => {
                    log::warn!("{}: could not update: {error}", offer.id);
                    if may_pass(&error) {
                        again = RETRY;
                    }
                    self.save_problem(offer, address.address(), Some(&error)).await?;
                }
            }
        }
        Ok((index, again))
    }

    /// Installs the update of a plugin, if there is one, or keeps it until someone agrees to its hosts.
    async fn check_offer(
        &self,
        host: &Host,
        address: &RepoAddress,
        offer: &IndexPlugin,
    ) -> Result<(), RepoError> {
        let loaded = &self.0.loaded;
        let row = self.library().installed_plugin(&offer.id)?;
        let row = row.as_ref();
        let repo = address.address();
        if row.is_none() && !loaded.bundled.contains_key(&offer.id) {
            return Ok(());
        }
        if loaded.check_author(&offer.id, &offer.key, row, repo).is_err() {
            // Others may have a plugin with the same ID, but where it is from, this is news.
            let home = row.is_some_and(|row| row.repo == repo);
            let ours = repo == OWN_REPO;
            return match (ours, home) {
                (true, _) => Err(RepoError::Blocked(Blocked::NotOurs)),
                (false, true) => Err(PluginError::OtherKey.into()),
                (false, false) => Ok(()),
            };
        }
        let Some(release) = offer.newest(API) else { return Ok(()) };
        let version = release.version;
        let (present, _) = loaded.present(&offer.id, row);
        let highest = row.map_or(0, |row| row.highest);
        let skipped = row.and_then(|row| row.skipped).is_some_and(|skipped| version <= skipped);
        let waits = row.is_some_and(|row| {
            row.files.iter().any(|file| file.waiting && file.version >= version && file.api == API)
        });
        if version < highest || skipped || waits || present.is_some_and(|now| version <= now) {
            // The repo no longer has what was refused, or it was installed in another way.
            return Ok(self.save_problem(offer, repo, None).await?);
        }

        let plugin = host.download(address, offer, version).await?;
        let _busy = loaded.busy.lock().await;
        // Much can have changed in the meantime.
        let row = self.0.allowed(&plugin)?;
        if row.is_none() && !loaded.bundled.contains_key(&offer.id) {
            return Ok(());
        }
        if row.as_ref().and_then(|row| row.skipped).is_some_and(|skipped| version <= skipped) {
            return Ok(());
        }
        let info = plugin.info();
        let (_, hosts) = loaded.present(&offer.id, row.as_ref());
        if hosts.new_in(&info.site_hosts, &info.media_hosts).is_empty() {
            return self.put(&plugin);
        }
        self.keep_waiting(host, row, &plugin)
    }

    /// Keeps an update for later. Whoever calls this has `busy`.
    fn keep_waiting(
        &self,
        host: &Host,
        row: Option<InstalledRow>,
        plugin: &PreparedPlugin,
    ) -> Result<(), RepoError> {
        let folder = host.folder.as_ref().ok_or(RepoError::Unavailable)?;
        let version = plugin.info().version;
        plugin.save(folder)?;
        let name = &plugin.info().name;
        let mut row =
            row.unwrap_or_else(|| about(&plugin.info().id, name, &plugin.key, &plugin.repo));
        let (old, files) = row
            .files
            .into_iter()
            .partition::<Vec<_>, _>(|file| file.waiting || file.version == version);
        row.files = files;
        row.files.push(plugin.row(true));
        row.problem = None;
        self.library().put_plugin(&row, false)?;
        let old = old.iter().map(|file| file.version).filter(|old| *old != version);
        super::delete_files(folder, &row.site, old);
        log::info!("{}: version {version} waits, because it has new hosts", row.site);
        self.0.loaded.changed();
        Ok(())
    }

    /// Notes why an update was refused, or that this is over.
    async fn save_problem(
        &self,
        offer: &IndexPlugin,
        repo: &str,
        error: Option<&RepoError>,
    ) -> Result<(), LibraryError> {
        let loaded = &self.0.loaded;
        let _busy = loaded.busy.lock().await;
        let row = self.library().installed_plugin(&offer.id)?;
        let site = loaded.bundled.get(&offer.id);
        let mut row = match (row, site, error) {
            (Some(row), ..) => row,
            (None, Some(site), Some(_)) => {
                let key = loaded.key.as_deref().unwrap_or_default();
                about(&offer.id, &site.info().name, key, repo)
            }
            // There is nothing to forget, or it was removed.
            _ => return Ok(()),
        };
        // Several repos can have the plugin, and one that works says nothing about the other.
        let source = match loaded.active_plugin(&offer.id).map(|active| active.source) {
            Some(PluginSource::App) => OWN_REPO,
            _ => &row.repo,
        };
        if error.is_none() && source != repo {
            return Ok(());
        }
        let problem = error.map(|error| words::repo_error(&row.name, error));
        if row.problem != problem {
            row.problem = problem;
            self.library().put_plugin(&row, false)?;
            loaded.changed();
        }
        Ok(())
    }
}

/// For a plugin that came with the app and of which nothing else is known yet.
fn about(id: &str, name: &str, key: &str, repo: &str) -> InstalledRow {
    InstalledRow {
        site: id.into(),
        name: name.into(),
        key: key.into(),
        repo: repo.into(),
        ..InstalledRow::default()
    }
}

fn millis(time: Duration) -> i64 {
    time.as_millis().try_into().unwrap_or(i64::MAX)
}
