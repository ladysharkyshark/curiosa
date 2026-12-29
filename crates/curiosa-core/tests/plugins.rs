//! Plugins from repos: the rules in `docs/plugin-repos.md`, with made-up repos.

mod common {
    #[path = "../common/mod.rs"]
    mod build;
    #[path = "../common/repo.rs"]
    pub mod repo;
    pub use build::build;
}

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::repo::{Net, key, plugin, sign};
use curiosa_core::types::{Query, VideoPage};
use curiosa_core::{
    Blocked, CallError, Core, InstalledPlugin, Library, OWN_REPO, PluginError, PluginSource,
    RepoError, SettingValue, Setup, Site,
};
use minisign::KeyPair;
use tempfile::TempDir;

/// What someone pastes, and where the files are.
const REPO: &str = "https://github.com/someone/plugins";
const FILES: &str = "https://raw.githubusercontent.com/someone/plugins/HEAD/";
const OTHER: &str = "https://other.test/";
const OURS: &str = "https://raw.githubusercontent.com/ladysharkyshark/curiosa-plugins/HEAD/";
const NO_HOSTS: (&str, &str) = ("", "");

/// A computer with the app, and the internet around it.
struct World {
    net: Arc<Net>,
    folder: TempDir,
    ours: KeyPair,
    author: KeyPair,
}

impl World {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in ["bundled", "own"] {
            std::fs::create_dir(folder.path().join(name)).unwrap();
        }
        Self { net: Arc::default(), folder, ours: key(), author: key() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Starts the app.
    async fn start(&self) -> Core {
        let setup = Setup {
            bundled: Some(self.path("bundled")),
            own: Some(self.path("own")),
            installed: Some(self.path("installed")),
            key: Some(self.ours.pk.to_base64()),
            fetch: Some(self.net.clone()),
            ..Setup::default()
        };
        Core::load(setup, Library::open(&self.path("library.db")).unwrap()).await.unwrap()
    }

    /// Comes with the app.
    fn bundle(&self, id: &str, version: u32) {
        std::fs::write(
            self.path("bundled").join(format!("{id}.wasm")),
            plugin(id, version, NO_HOSTS),
        )
        .unwrap();
    }

    fn publish(&self, id: &str, version: u32) {
        self.net.publish(FILES, &self.author, id, version, NO_HOSTS);
    }

    /// The app with version 1 of the plugin `a` from the repo.
    async fn with_plugin(&self) -> Core {
        self.publish("a", 1);
        let core = self.start().await;
        core.add_repo(REPO).await.unwrap();
        install(&core, REPO, "a").await.unwrap();
        self.net.asked();
        core
    }

    fn files(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.path("installed")).unwrap();
        let files = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut files: Vec<_> = files.filter(|name| name.ends_with(".wasm")).collect();
        files.sort();
        files
    }
}

async fn install(core: &Core, repo: &str, id: &str) -> Result<(), RepoError> {
    core.install_plugin(core.prepare_plugin(repo, id).await?).await
}

fn version(core: &Core, id: &str) -> Option<u32> {
    core.site(id).map(|site| site.info().version)
}

fn installed(core: &Core, id: &str) -> InstalledPlugin {
    core.plugins().unwrap().installed.into_iter().find(|plugin| plugin.id == id).unwrap()
}

async fn search(site: Arc<dyn Site>, text: &str) -> Result<VideoPage, CallError> {
    let query = Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    };
    site.search(query, None).await
}

#[tokio::test]
async fn installs_a_plugin_from_a_git_address() {
    let world = World::new();
    world.publish("a", 1);
    let core = world.start().await;
    let mut changes = core.plugin_changes();
    core.add_repo(&format!("{REPO}.git/")).await.unwrap();
    assert!(matches!(core.add_repo(REPO).await, Err(RepoError::Known)));
    tokio::time::timeout(Duration::from_secs(1), changes.next()).await.unwrap();

    let plugins = core.plugins().unwrap();
    let repo = &plugins.repos[1];
    assert_eq!((repo.address.as_str(), repo.name.as_deref()), (REPO, Some("Test repo")));
    assert!(repo.checked.is_some() && repo.problem.is_none() && !repo.ours && repo.plugins == 1);
    let offer = &plugins.offered[0];
    assert_eq!((offer.name.as_str(), offer.version, offer.blocked), ("A", Some(1), None));

    // Nothing happens before someone has seen this.
    let prepared = core.prepare_plugin(REPO, "a").await.unwrap();
    assert_eq!(prepared.info().site_hosts, ["www.example.com"]);
    assert_eq!((prepared.key(), prepared.repo()), (world.author.pk.to_base64().as_str(), REPO));
    assert!(core.sites().is_empty());
    core.install_plugin(prepared).await.unwrap();
    assert_eq!(version(&core, "a"), Some(1));
    let plugin = installed(&core, "a");
    assert_eq!(plugin.source, PluginSource::Repo(REPO.into()));
    assert!(plugin.works && plugin.can_remove && plugin.earlier.is_none());
    assert!(core.plugins().unwrap().offered.is_empty());

    drop(core);
    let core = world.start().await;
    assert_eq!(version(&core, "a"), Some(1));
    assert_eq!(core.plugins().unwrap().repos[1], *repo);
}

#[tokio::test]
async fn updates_go_back_and_skip_what_was_left() {
    let world = World::new();
    let core = world.with_plugin().await;
    world.publish("a", 2);
    core.check_plugins().await.unwrap();
    assert_eq!((version(&core, "a"), installed(&core, "a").earlier), (Some(2), Some(1)));

    // Only what is new is downloaded.
    world.net.asked();
    core.check_plugins().await.unwrap();
    assert!(world.net.asked().iter().all(|url| url.ends_with("index.json")));

    core.go_back("a").await.unwrap();
    assert_eq!((version(&core, "a"), installed(&core, "a").skipped), (Some(1), Some(2)));
    assert!(matches!(core.go_back("a").await, Err(RepoError::NoEarlier)));
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(1));
    drop(core);
    let core = world.start().await;
    assert_eq!(version(&core, "a"), Some(1));

    world.publish("a", 3);
    core.check_plugins().await.unwrap();
    let plugin = installed(&core, "a");
    assert_eq!((plugin.version, plugin.earlier, plugin.skipped), (3, Some(1), None));
    assert_eq!(world.files(), ["a-1.wasm", "a-3.wasm"]);
}

#[tokio::test]
async fn refuses_other_keys_and_changed_files() {
    let world = World::new();
    let core = world.with_plugin().await;
    // The repo has the right key, but somebody else has signed.
    let thief = key();
    world.publish("a", 2);
    world.net.put(&format!("{FILES}a-2.wasm.minisig"), sign(&thief, &plugin("a", 2, NO_HOSTS)));
    core.check_plugins().await.unwrap();
    let problem = installed(&core, "a").problem.unwrap();
    assert!(problem.contains("another key"), "{problem}");
    // The file is not the signed one.
    world.net.put(
        &format!("{FILES}a-2.wasm.minisig"),
        sign(&world.author, &plugin("a", 2, ("evil.test", ""))),
    );
    core.check_plugins().await.unwrap();
    let problem = installed(&core, "a").problem.unwrap();
    assert!(problem.contains("isn't the file that its author signed"), "{problem}");
    // The repo itself has another key.
    world.net.publish(FILES, &thief, "a", 3, NO_HOSTS);
    core.check_plugins().await.unwrap();
    let problem = installed(&core, "a").problem.unwrap();
    assert!(problem.contains("another key"), "{problem}");
    assert_eq!(version(&core, "a"), Some(1));

    // It goes away with a good one.
    world.publish("a", 4);
    core.check_plugins().await.unwrap();
    assert_eq!((version(&core, "a"), installed(&core, "a").problem), (Some(4), None));
}

#[tokio::test]
async fn an_id_belongs_to_one_author() {
    let world = World::new();
    world.bundle("ours", 1);
    let core = world.with_plugin().await;
    let other = key();
    for id in ["a", "ours", "b"] {
        world.net.publish(OTHER, &other, id, 9, NO_HOSTS);
    }
    core.add_repo(OTHER).await.unwrap();
    core.check_plugins().await.unwrap();
    assert_eq!((version(&core, "a"), version(&core, "ours")), (Some(1), Some(1)));
    assert_eq!(installed(&core, "a").problem, None);

    let offered = core.plugins().unwrap().offered;
    let offered: Vec<_> = offered.iter().map(|offer| (offer.id.as_str(), offer.blocked)).collect();
    let expected =
        [("a", Some(Blocked::OtherAuthor)), ("ours", Some(Blocked::NotOurs)), ("b", None)];
    assert_eq!(offered, expected);
    let error = core.prepare_plugin(OTHER, "a").await.unwrap_err();
    assert!(matches!(error, RepoError::Blocked(Blocked::OtherAuthor)));

    // One of them was looked at before the other was installed.
    let prepared = core.prepare_plugin(OTHER, "b").await.unwrap();
    world.publish("b", 1);
    install(&core, REPO, "b").await.unwrap();
    let error = core.install_plugin(prepared).await.unwrap_err();
    assert!(matches!(error, RepoError::Blocked(Blocked::OtherAuthor)));

    // After removing the plugin, the other can have the ID.
    core.remove_plugin("a").await.unwrap();
    assert_eq!(version(&core, "a"), None);
    assert!(!world.files().contains(&"a-1.wasm".into()));
    install(&core, OTHER, "a").await.unwrap();
    assert_eq!(version(&core, "a"), Some(9));
}

#[tokio::test]
async fn our_own_plugins_need_our_key() {
    let world = World::new();
    world.bundle("ours", 2);
    let core = world.start().await;
    assert!(matches!(core.remove_plugin("ours").await, Err(RepoError::ComesWithApp)));
    world.net.publish(OURS, &world.author, "ours", 3, NO_HOSTS);
    world.net.publish(OURS, &world.author, "new", 1, NO_HOSTS);
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "ours"), Some(2));
    assert!(installed(&core, "ours").problem.unwrap().contains("isn't signed by us"));
    let error = core.prepare_plugin(OWN_REPO, "new").await.unwrap_err();
    assert!(matches!(error, RepoError::Blocked(Blocked::NotOurs)));

    world.net.publish(OURS, &world.ours, "ours", 3, NO_HOSTS);
    core.check_plugins().await.unwrap();
    let plugin = installed(&core, "ours");
    assert_eq!((plugin.version, plugin.earlier, plugin.problem), (3, Some(2), None));
    assert!(!plugin.can_remove);
    // Back to the one that came with the app.
    core.go_back("ours").await.unwrap();
    assert_eq!(installed(&core, "ours").source, PluginSource::App);
    drop(core);
    let core = world.start().await;
    assert_eq!(version(&core, "ours"), Some(2));
    drop(core);
    // Until the app itself has a newer one.
    world.bundle("ours", 4);
    let core = world.start().await;
    assert_eq!(installed(&core, "ours").source, PluginSource::App);
    assert_eq!(version(&core, "ours"), Some(4));
}

#[tokio::test]
async fn asks_before_an_update_contacts_new_hosts() {
    let world = World::new();
    let core = world.with_plugin().await;
    world.net.publish(FILES, &world.author, "a", 2, ("login.test", "pictures.test"));
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(1));
    let waiting = installed(&core, "a").waiting.unwrap();
    assert_eq!((waiting.version, &waiting.new_site_hosts[..]), (2, &["login.test".into()][..]));
    assert_eq!(waiting.new_media_hosts, ["pictures.test"]);

    // It still waits after a restart, without another download.
    drop(core);
    let core = world.start().await;
    assert_eq!(installed(&core, "a").waiting, Some(waiting));
    world.net.asked();
    core.check_plugins().await.unwrap();
    assert!(world.net.asked().iter().all(|url| url.ends_with("index.json")));

    // Nobody has seen the hosts of this one yet.
    world.net.publish(FILES, &world.author, "a", 3, ("login.test", "more.test"));
    core.check_plugins().await.unwrap();
    assert!(matches!(core.update_plugin("a", 2).await, Err(RepoError::NotWaiting)));
    assert_eq!(world.files(), ["a-1.wasm", "a-3.wasm"]);
    core.update_plugin("a", 3).await.unwrap();
    let plugin = installed(&core, "a");
    assert_eq!((plugin.version, plugin.waiting, plugin.earlier), (3, None, Some(1)));
    // From now on, these are fine.
    world.net.publish(FILES, &world.author, "a", 4, ("login.test", ""));
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(4));
}

#[tokio::test]
async fn a_repo_cannot_go_back() {
    let world = World::new();
    let core = world.with_plugin().await;
    world.publish("a", 5);
    core.check_plugins().await.unwrap();
    world.publish("a", 4);
    world.net.change_index(FILES, |index| {
        index.plugins[0].releases.retain(|release| release.version == 4);
    });
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(5));
    let error = core.prepare_plugin(REPO, "a").await.unwrap_err();
    assert!(matches!(error, RepoError::Older(5)));
}

#[tokio::test]
async fn calls_finish_with_the_plugin_that_they_began_with() {
    let world = World::new();
    let core = world.with_plugin().await;
    world.net.put("https://www.example.com/slow", "");
    let mut call = tokio::spawn(search(core.site("a").unwrap(), "https://www.example.com/slow"));
    // Until the call waits for the site.
    while !world.net.asked().iter().any(|url| url.ends_with("slow")) {
        assert!(!call.is_finished());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    world.publish("a", 2);
    core.check_plugins().await.unwrap();
    core.remove_plugin("a").await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(50), &mut call).await.is_err());
    world.net.slow.add_permits(1);
    assert_eq!(call.await.unwrap().unwrap().items[0].title, "https://www.example.com/slow");
}

#[tokio::test]
async fn a_damaged_file_falls_back_and_is_repaired() {
    let world = World::new();
    let core = world.with_plugin().await;
    world.publish("a", 2);
    core.check_plugins().await.unwrap();
    drop(core);
    let file = world.path("installed").join("a-2.wasm");
    std::fs::write(&file, "damaged").unwrap();
    let core = world.start().await;
    assert_eq!(version(&core, "a"), Some(1));
    assert!(matches!(&core.failed(), [(path, PluginError::Changed)] if *path == file));
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(2));

    // Without any that works, it can still get a new one or be removed.
    drop(core);
    for name in world.files() {
        std::fs::remove_file(world.path("installed").join(name)).unwrap();
    }
    let core = world.start().await;
    assert_eq!(version(&core, "a"), None);
    let plugin = installed(&core, "a");
    assert!(!plugin.works && plugin.can_remove && plugin.version == 2);
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(2));
}

fn sql(world: &World, sql: &str) {
    let db = rusqlite::Connection::open(world.path("library.db")).unwrap();
    db.execute_batch(sql).unwrap();
}

/// Runs the daily check until it waits for the next time. That has no fixed limit, because a busy computer can
/// take many seconds to compile a plugin.
async fn run_updates(core: &Core) {
    let mut updates = std::pin::pin!(core.run_plugin_updates());
    loop {
        let _ = tokio::time::timeout(Duration::from_millis(50), &mut updates).await;
        if !core.plugins().unwrap().checking {
            break;
        }
    }
}

#[tokio::test]
async fn a_new_app_gets_new_plugins_at_once() {
    let world = World::new();
    drop(world.with_plugin().await);
    // As if an older app had installed it.
    sql(&world, "UPDATE plugin_files SET api = '0.1'; UPDATE plugin_repos SET due = 9e15;");
    let core = world.start().await;
    assert!(!installed(&core, "a").works);
    world.publish("a", 2);
    run_updates(&core).await;
    assert_eq!(version(&core, "a"), Some(2));
}

#[tokio::test]
async fn checks_once_a_day_and_goes_on_without_a_broken_repo() {
    let world = World::new();
    let core = world.with_plugin().await;
    core.add_repo(OTHER).await.unwrap_err();
    assert_eq!(core.plugins().unwrap().repos.len(), 2);
    world.net.publish(OTHER, &world.author, "b", 1, NO_HOSTS);
    core.add_repo(OTHER).await.unwrap();
    core.check_plugins().await.unwrap();
    world.net.asked();
    world.publish("a", 2);
    run_updates(&core).await;
    assert_eq!((version(&core, "a"), world.net.asked().len()), (Some(1), 0));

    // A day later. The first repo is ours, which doesn't exist here.
    sql(&world, "UPDATE plugin_repos SET due = due - 86400000");
    world.net.put(&format!("{OTHER}index.json"), "nonsense");
    run_updates(&core).await;
    assert_eq!(version(&core, "a"), Some(2));
    let plugins = core.plugins().unwrap();
    let problems: Vec<_> = plugins.repos.iter().map(|repo| repo.problem.is_some()).collect();
    assert_eq!((problems, plugins.checking), (vec![true, false, true], false));
    // What is known of the broken one is still there.
    assert_eq!(plugins.offered[0].id, "b");

    core.remove_repo(REPO).unwrap();
    world.publish("a", 3);
    core.check_plugins().await.unwrap();
    assert_eq!(version(&core, "a"), Some(2));
}

#[tokio::test]
async fn only_follows_redirects_to_https() {
    let world = World::new();
    world.publish("a", 1);
    let core = world.start().await;
    world.net.put(&format!("{OTHER}index.json"), format!("to {FILES}index.json"));
    core.add_repo(OTHER).await.unwrap();
    world.net.put("https://http.test/index.json", "to http://other.test/index.json");
    let error = core.add_repo("https://http.test/").await.unwrap_err();
    assert!(matches!(error, RepoError::Request(_)), "{error}");
    assert!(world.net.asked().iter().all(|url| url.starts_with("https:")));
    // Longer than an index can be.
    world.net.put("https://long.test/index.json", vec![b' '; (1 << 20) + 1]);
    assert!(matches!(core.add_repo("https://long.test/").await, Err(RepoError::Request(_))));
}

#[tokio::test]
async fn someones_own_file_comes_first() {
    let world = World::new();
    let core = world.with_plugin().await;
    drop(core);
    let own = world.path("own").join("mine.wasm");
    std::fs::write(&own, plugin("a", 7, NO_HOSTS)).unwrap();
    std::fs::write(world.path("own").join("b.wasm"), plugin("b", 7, NO_HOSTS)).unwrap();
    let core = world.start().await;
    // The one beneath it still gets its updates.
    world.publish("a", 2);
    world.publish("b", 8);
    core.check_plugins().await.unwrap();
    let plugin = installed(&core, "a");
    assert_eq!((plugin.version, plugin.source, plugin.earlier), (7, PluginSource::OwnFile, None));
    let error = install(&core, REPO, "b").await.unwrap_err();
    assert!(matches!(error, RepoError::Blocked(Blocked::OwnFile)));
    drop(core);
    std::fs::remove_file(own).unwrap();
    assert_eq!(version(&world.start().await, "a"), Some(2));
}

/// Otherwise the plugin of someone else could use it.
#[tokio::test]
async fn the_login_and_settings_only_stay_with_the_same_author() {
    let world = World::new();
    let core = world.with_plugin().await;
    let log_in = |site: &str| {
        let columns = "(site, name, premium, engine, cookies)";
        sql(&world, &format!("INSERT INTO logins {columns} VALUES ('{site}', 'Ann', 0, 0, '[]')"));
        // The settings can have the address of someone's own server.
        let text = SettingValue::Text("private".into());
        let values = [("greeting".into(), text)].into();
        core.library().change_settings(|s| drop(s.plugins.insert(site.into(), values))).unwrap();
    };
    let kept = || core.library().settings().plugins.len();
    let logins = || core.library().logins().unwrap().len();
    log_in("a");
    world.publish("a", 2);
    core.check_plugins().await.unwrap();
    assert_eq!((version(&core, "a"), logins()), (Some(2), 1));
    core.go_back("a").await.unwrap();
    assert_eq!((logins(), kept()), (1, 1));
    core.remove_plugin("a").await.unwrap();
    assert_eq!((logins(), kept()), (0, 0));
    // From an own file that is gone now, for example.
    log_in("b");
    world.publish("b", 1);
    install(&core, REPO, "b").await.unwrap();
    assert_eq!((logins(), kept()), (0, 0));
}

#[tokio::test]
async fn files_that_nobody_knows_are_deleted() {
    let world = World::new();
    drop(world.with_plugin().await);
    let write = |name: &str, hours: u64| {
        let file = std::fs::File::create(world.path("installed").join(name)).unwrap();
        let age = Duration::from_secs(hours * 60 * 60);
        file.set_modified(std::time::SystemTime::now() - age).unwrap();
    };
    write("a-2.wasm", 2);
    // Another window can be busy with this one.
    write("a-3.wasm", 0);
    world.start().await;
    assert_eq!(world.files(), ["a-1.wasm", "a-3.wasm"]);
    assert!(Path::new(&world.path("installed").join("a-1.wasm.minisig")).exists());
}
