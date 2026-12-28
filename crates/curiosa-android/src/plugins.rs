//! The plugins of the sites, and the repos that they come from.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use curiosa_core::{Answer, PreparedPlugin, RepoError, l10n, words};

use crate::core::{Core, Problem};
use crate::run::{Listener, Stop, enter, log_problem, run, start};

/// Everything about plugins. There is only one of these, because installing goes on when someone leaves
/// the page.
#[derive(uniffi::Object)]
pub struct Plugins {
    inner: Arc<Inner>,
    /// Listens to changes that nobody asked for, such as an update.
    _changes: Stop,
}

struct Inner {
    core: curiosa_core::Core,
    listener: Arc<dyn Listener>,
    now: Mutex<Now>,
}

/// One thing at a time.
#[derive(Default)]
struct Now {
    /// What it waits for, and the words for that.
    busy: Option<PluginWords>,
    work: Option<Stop>,
    question: Option<(PluginPlace, PreparedPlugin)>,
    /// What came of the last thing.
    told: Option<PluginWords>,
    /// The repo that was removed last.
    removed: String,
}

/// Where something is told, which is next to the button that did it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PluginPlace {
    /// A site that is here.
    Site {
        /// Its ID.
        id: String,
    },
    /// A plugin of a repo.
    Offer {
        /// The address of the repo.
        repo: String,
        /// The ID of the plugin.
        id: String,
    },
    /// Below the sites that can be added.
    Offers,
    /// Below the field for an address.
    Add,
}

/// Something to tell.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginWords {
    /// Where.
    pub place: PluginPlace,
    /// What.
    pub words: String,
    /// Whether it says that something failed.
    pub failed: bool,
}

/// A site with a plugin.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginRow {
    /// The ID of the site.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The version of the plugin.
    pub version: u32,
    /// Whether it works with this version of the app.
    pub works: bool,
    /// What there is to say about it.
    pub about: String,
    /// Where it is from.
    pub from: String,
    /// Which hosts it may connect to.
    pub connects: Option<String>,
    /// The update that waits, for [`Plugins::update`], and what someone agrees to with it.
    pub update: Option<PluginUpdate>,
    /// Why it wasn't updated.
    pub problem: Option<String>,
    /// The words for [`Plugins::go_back`], if there is an earlier version.
    pub go_back: Option<String>,
    /// The question before [`Plugins::remove`], if that is possible.
    pub remove: Option<String>,
}

/// An update that someone has to agree to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginUpdate {
    /// Its version.
    pub version: u32,
    /// What is new in it.
    pub words: String,
}

/// A site that can be added.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OfferRow {
    /// The address of the repo.
    pub repo: String,
    /// The ID of the site.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The newest version that works here.
    pub version: Option<u32>,
    /// What there is to say about it.
    pub about: String,
    /// Whether [`Plugins::look`] makes sense.
    pub can_install: bool,
}

/// A repo with plugins.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RepoRow {
    /// Where it is.
    pub address: String,
    /// What it is called.
    pub name: String,
    /// What there is to say about it.
    pub about: String,
    /// Why it can't be read.
    pub problem: Option<String>,
}

/// What someone should know before they install a plugin.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct InstallQuestion {
    /// Which one.
    pub place: PluginPlace,
    /// The question first, and then the details.
    pub words: Vec<String>,
}

/// Everything about plugins now.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginsView {
    /// The sites that are here, by name.
    pub sites: Vec<PluginRow>,
    /// Files that can't be used, and why.
    pub failed: Vec<String>,
    /// Those that can be added.
    pub offers: Vec<OfferRow>,
    /// Where they come from.
    pub repos: Vec<RepoRow>,
    /// Whether it is looking for updates.
    pub checking: bool,
    /// What it does now. Everything else has to wait.
    pub busy: Option<PluginWords>,
    /// What came of the last thing.
    pub told: Option<PluginWords>,
    /// Someone has to answer it with [`Plugins::install`] or [`Plugins::cancel`].
    pub question: Option<InstallQuestion>,
    /// The repo that was removed last, to undo that.
    pub removed: String,
}

#[uniffi::export]
impl Core {
    /// Everything about plugins. `listener` also hears of updates.
    pub fn plugins(&self, listener: Arc<dyn Listener>) -> Arc<Plugins> {
        let inner = Arc::new(Inner { core: self.core.clone(), listener, now: Mutex::default() });
        let page = Arc::downgrade(&inner);
        let mut changes = self.core.plugin_changes();
        let changes = start(async move {
            loop {
                changes.next().await;
                let Some(page) = page.upgrade() else { return };
                page.listener.changed();
            }
        });
        Arc::new(Plugins { inner, _changes: changes })
    }

    /// Looks for updates of plugins once a day, and installs them. Runs until it is cancelled.
    pub async fn run_plugin_updates(&self) {
        // It would only find out that our own repo is missing on the made-up internet.
        if cfg!(not(feature = "made-up")) {
            run(self.core.run_plugin_updates()).await;
        }
    }
}

#[uniffi::export]
impl Plugins {
    /// As it is now.
    pub fn read(&self) -> PluginsView {
        let core = &self.inner.core;
        let plugins = log_problem(core.plugins()).unwrap_or_default();
        let off = core.library().settings().sites_off;
        let sites = plugins.installed.iter().map(|plugin| PluginRow {
            id: plugin.id.clone(),
            name: plugin.name.clone(),
            version: plugin.version,
            works: plugin.works,
            about: words::about_site(core, &plugins, plugin, !off.contains(&plugin.id)),
            from: words::plugin_source(&plugin.source),
            connects: words::plugin_connects(core, &plugin.id),
            update: plugin.waiting.as_ref().map(|update| PluginUpdate {
                version: update.version,
                words: words::waiting_update(update),
            }),
            problem: plugin.problem.clone(),
            go_back: plugin.earlier.map(|version| l10n().go_back_to(version)),
            remove: plugin.can_remove.then(|| {
                let question = l10n().remove_question(plugin.name.as_str());
                format!("{question}\n\n{}", l10n().remove_question_details())
            }),
        });
        let mut sites: Vec<_> = sites.collect();
        sites.sort_by(|a, b| a.name.cmp(&b.name));
        let failed = core.failed().iter().map(|(file, error)| {
            // The folder says nothing to people on a phone.
            let file = file.file_name().unwrap_or_default().display().to_string();
            l10n().file_fails(file, error.to_string())
        });
        let offers = plugins.offered.iter().map(|offer| {
            let (about, can_install) = words::about_offer(offer);
            let (repo, id, name) = (offer.repo.clone(), offer.id.clone(), offer.name.clone());
            OfferRow { repo, id, name, version: offer.version, about, can_install }
        });
        let repos = plugins.repos.iter().map(|repo| RepoRow {
            address: repo.address.clone(),
            name: words::repo_name(repo).into(),
            about: words::about_repo(core, repo),
            problem: repo.problem.clone(),
        });
        let now = self.inner.now();
        let question = now.question.as_ref().map(|(place, plugin)| InstallQuestion {
            place: place.clone(),
            words: words::before_install(plugin),
        });
        PluginsView {
            sites,
            failed: failed.collect(),
            offers: offers.collect(),
            repos: repos.collect(),
            checking: plugins.checking,
            busy: now.busy.clone(),
            told: now.told.clone(),
            question,
            removed: now.removed.clone(),
        }
    }

    /// Downloads and checks a plugin of a repo, to ask whether to install it.
    pub fn look(&self, repo: String, id: String) {
        let _runtime = enter();
        let answer = self.inner.core.prepare_plugin(&repo, &id);
        let name = self.inner.name(&id);
        let place = PluginPlace::Offer { repo, id };
        self.inner.start(place.clone(), l10n().plugin_loads(), answer, move |now, result| {
            match result {
                Ok(plugin) => now.question = Some((place, plugin)),
                Err(error) => now.failed(place, words::repo_error(&name, &error)),
            }
        });
    }

    /// Installs what the question is about.
    pub fn install(&self) {
        let Some((place, plugin)) = self.inner.now().question.take() else {
            log::warn!("there is no plugin to install");
            return;
        };
        let (id, name) = (plugin.info().id.clone(), plugin.info().name.clone());
        let answer = self.inner.core.install_plugin(plugin);
        let done = (PluginPlace::Offers, l10n().plugin_installed());
        log::info!("{id}: someone installs its plugin");
        self.inner.finish(place, l10n().plugin_installs(), name, answer, done);
    }

    /// Doesn't install it.
    pub fn cancel(&self) {
        self.inner.now().question = None;
        self.inner.listener.changed();
    }

    /// Agrees to the new hosts of an update.
    pub fn update(&self, id: String, version: u32) {
        let answer = self.inner.core.update_plugin(&id, version);
        self.inner.of_site(id, l10n().plugin_updates(), answer, l10n().plugin_updated());
    }

    /// Uses the earlier version of a plugin again.
    pub fn go_back(&self, id: String) {
        let answer = self.inner.core.go_back(&id);
        self.inner.of_site(id, l10n().plugin_goes_back(), answer, String::new());
    }

    /// Removes a plugin.
    pub fn remove(&self, id: String) {
        let answer = self.inner.core.remove_plugin(&id);
        let name = self.inner.name(&id);
        let done = (PluginPlace::Offers, l10n().plugin_removed());
        let place = PluginPlace::Site { id };
        self.inner.finish(place, l10n().plugin_removes(), name, answer, done);
    }

    /// Adds a repo.
    pub fn add_repo(&self, address: String) {
        let _runtime = enter();
        let answer = self.inner.core.add_repo(&address);
        let name = words::bare(address.trim()).to_owned();
        let done = (PluginPlace::Add, l10n().repo_added());
        self.inner.finish(PluginPlace::Add, l10n().repo_loads(), name, answer, done);
    }

    /// Removes a repo. The sites from it stay.
    pub fn remove_repo(&self, address: String) {
        let result = self.inner.core.remove_repo(&address);
        let mut now = self.inner.now();
        match result {
            Ok(()) => {
                now.removed = address;
                now.worked(PluginPlace::Add, l10n().repo_removed());
            }
            Err(error) => now.failed(PluginPlace::Add, l10n().not_saved(error.to_string())),
        }
        drop(now);
        self.inner.listener.changed();
    }

    /// Looks for updates in all repos. The repos and sites say what came of it.
    pub async fn check(&self) -> Result<(), Problem> {
        self.inner.now().told = None;
        let check = self.inner.core.check_plugins();
        Ok(run(check).await?)
    }
}

impl Now {
    fn worked(&mut self, place: PluginPlace, words: String) {
        self.told = (!words.is_empty()).then_some(PluginWords { place, words, failed: false });
    }

    fn failed(&mut self, place: PluginPlace, words: String) {
        self.told = Some(PluginWords { place, words, failed: true });
    }
}

impl Inner {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a site is called, also if it isn't installed.
    fn name(&self, id: &str) -> String {
        let plugins = log_problem(self.core.plugins()).unwrap_or_default();
        let installed = plugins.installed.into_iter().map(|plugin| (plugin.id, plugin.name));
        let offered = plugins.offered.into_iter().map(|plugin| (plugin.id, plugin.name));
        let name = installed.chain(offered).find(|(other, _)| *other == id);
        name.map_or_else(|| id.to_owned(), |(_, name)| name)
    }

    /// Begins something, unless something else goes on.
    fn start<T: Send + 'static>(
        self: &Arc<Self>,
        place: PluginPlace,
        words: String,
        answer: Answer<'static, T, RepoError>,
        done: impl FnOnce(&mut Now, Result<T, RepoError>) + Send + 'static,
    ) {
        let mut now = self.now();
        if now.busy.is_some() {
            return;
        }
        (now.question, now.told) = (None, None);
        now.busy = Some(PluginWords { place, words, failed: false });
        let page = Arc::downgrade(self);
        now.work = Some(start(async move {
            let result = answer.await;
            let Some(page) = page.upgrade() else { return };
            let mut now = page.now();
            now.busy = None;
            done(&mut now, result);
            drop(now);
            page.listener.changed();
        }));
        drop(now);
        self.listener.changed();
    }

    /// The same for what only works or fails.
    fn finish(
        self: &Arc<Self>,
        place: PluginPlace,
        words: String,
        name: String,
        answer: Answer<'static, (), RepoError>,
        (good, told): (PluginPlace, String),
    ) {
        self.start(place.clone(), words, answer, move |now, result| match result {
            Ok(()) => {
                now.removed.clear();
                now.worked(good, told);
            }
            Err(error) => {
                log::warn!("{name}: {error}");
                now.failed(place, words::repo_error(&name, &error));
            }
        });
    }

    fn of_site(
        self: &Arc<Self>,
        id: String,
        words: String,
        answer: Answer<'static, (), RepoError>,
        told: String,
    ) {
        let name = self.name(&id);
        let place = PluginPlace::Site { id };
        self.finish(place.clone(), words, name, answer, (place, told));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Changes};

    #[test]
    fn tells_what_came_of_it() {
        let core = made_up::core();
        let waiting = Changes::default();
        let plugins = core.plugins(waiting.listener());
        let view = plugins.read();
        let names: Vec<_> = view.sites.iter().map(|site| site.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "Beta", "Gamma"]);
        assert_eq!(view.sites[0].about, "Is searched and shown");
        assert_eq!(view.sites[2].about, "Needs the address of your server in its settings");
        assert!(view.sites[0].remove.is_none(), "it came with the app");

        plugins.add_repo("not an address".into());
        let view = waiting.wait(|| Some(plugins.read()).filter(|view| view.told.is_some()));
        let told = view.told.unwrap();
        assert_eq!((told.place, told.failed), (PluginPlace::Add, true));
        assert_eq!(view.busy, None);

        plugins.remove("alpha".into());
        let view = waiting.wait(|| Some(plugins.read()).filter(|view| view.busy.is_none()));
        let told = view.told.unwrap();
        assert_eq!(told.place, PluginPlace::Site { id: "alpha".into() });
        assert!(told.failed && told.words.contains("Alpha"), "{}", told.words);
    }

    #[test]
    fn a_removed_repo_can_come_back() {
        let core = made_up::core();
        let plugins = core.plugins(Changes::default().listener());
        let repo = plugins.read().repos[0].address.clone();
        plugins.remove_repo(repo.clone());
        let view = plugins.read();
        assert!(view.repos.is_empty());
        assert_eq!(view.removed, repo);
        assert!(view.told.is_some_and(|told| !told.failed));
    }
}
