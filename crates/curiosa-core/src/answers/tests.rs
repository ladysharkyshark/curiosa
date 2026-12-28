use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;

use super::*;
use crate::library::{Login, Secret};
use crate::testing::item;
use crate::types::{Account, Comment, CreatorItem, Error, Features, HomeSection, Info, Video};
use crate::{CallError, Cookies, Engine, Library, PageRequest, Search, Site};

const MINUTE: Duration = Duration::from_secs(60);

/// Counts what it is asked.
struct Counting {
    info: Info,
    asked: AtomicU32,
    /// Makes every page different.
    pages: AtomicU32,
    build: AtomicU64,
    empty: Mutex<bool>,
    fails: Mutex<bool>,
    /// Answers wait for this, if it is there.
    wait: Mutex<Option<Arc<Notify>>>,
}

impl Counting {
    fn asked(&self) -> u32 {
        self.asked.swap(0, Relaxed)
    }

    fn page(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.asked.fetch_add(1, Relaxed);
        let number = self.pages.fetch_add(1, Relaxed);
        Box::pin(async move {
            let wait = self.wait.lock().unwrap().clone();
            if let Some(wait) = wait {
                wait.notified().await;
            }
            if *self.fails.lock().unwrap() {
                return Err(CallError::TimedOut);
            }
            let mut item = item(&format!("{cursor:?} {number}"));
            item.preview = Some("https://example.com/a.mp4?ip=192.0.2.1&b=1".into());
            let items = if *self.empty.lock().unwrap() { vec![] } else { vec![item] };
            Ok(VideoPage { items, next: Some("more".into()) })
        })
    }
}

impl Site for Counting {
    fn info(&self) -> &Info {
        &self.info
    }

    fn build(&self) -> u64 {
        self.build.load(Relaxed)
    }

    fn home(&self, _: HomeSection, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page(cursor)
    }

    fn search(&self, _: crate::types::Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page(cursor)
    }

    fn creator_videos(&self, _: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.page(cursor)
    }

    fn creator(&self, id: String) -> Answer<'_, Creator> {
        self.asked.fetch_add(1, Relaxed);
        let item = CreatorItem { id, name: "Name".into(), avatar: None, ai: false };
        let url = String::new();
        let creator = Creator { item, url, description: None, videos: None, subscribers: None };
        Box::pin(async { Ok(creator) })
    }

    fn comments(&self, _: String, _: Option<String>) -> Answer<'_, CommentPage> {
        self.asked.fetch_add(1, Relaxed);
        let comment = Comment {
            id: "1".into(),
            parent: None,
            author: "reader".into(),
            text: "words".into(),
            posted: Some(1),
            likes: Some(-1),
        };
        Box::pin(async { Ok(CommentPage { items: vec![comment], next: None }) })
    }

    fn video(&self, _: String) -> Answer<'_, Video> {
        self.asked.fetch_add(1, Relaxed);
        Box::pin(async { Err(Error::NotFound.into()) })
    }

    fn logged_in(&self, _: Cookies) -> Option<Arc<dyn Site>> {
        None
    }
}

fn core_in(library: Library) -> (Core, Arc<Counting>) {
    let info = Info {
        id: "fake".into(),
        name: "Fake".into(),
        version: 1,
        site_hosts: vec![],
        media_hosts: vec![],
        login_values: vec![],
        login_addresses: vec![],
        token_page: None,
        settings: vec![],
        features: Features::RECOMMENDED
            | Features::SEARCH
            | Features::CREATORS
            | Features::COMMENTS,
        sorts: vec![],
        filters: vec![],
    };
    let site = Arc::new(Counting {
        info,
        asked: AtomicU32::default(),
        pages: AtomicU32::default(),
        build: AtomicU64::new(u64::MAX),
        empty: Mutex::default(),
        fails: Mutex::default(),
        wait: Mutex::default(),
    });
    (Core::with_sites(vec![site.clone()], library), site)
}

fn core() -> (Core, Arc<Counting>) {
    let library = Library::in_memory().unwrap();
    // Stops its clock.
    library.wait(Duration::ZERO);
    core_in(library)
}

/// The ID of the video on a page.
async fn page(core: &Core, what: &What, cursor: Option<&str>) -> String {
    let request = PageRequest { site: "fake".into(), cursor: cursor.map(Into::into) };
    core.page(what, request).await.unwrap().items.remove(0).id
}

fn search(words: &str) -> What {
    What::Search(Search { uploaded_within: Some(MINUTE), ..Search::new(words) })
}

#[tokio::test]
async fn asks_only_once_until_it_is_old() {
    let (core, site) = core();
    let first = page(&core, &What::Home(HomeSection::Recommended), None).await;
    page(&core, &What::Home(HomeSection::Recommended), Some("more")).await;
    assert_eq!(site.asked(), 2);
    core.library().wait(29 * MINUTE);
    assert_eq!(page(&core, &What::Home(HomeSection::Recommended), None).await, first);
    page(&core, &What::Home(HomeSection::Recommended), Some("more")).await;
    assert_eq!(site.asked(), 0);
    core.library().wait(MINUTE);
    assert_ne!(page(&core, &What::Home(HomeSection::Recommended), None).await, first);
    assert_eq!(site.asked(), 1);

    // The time in the query changes, but the search is the same.
    for _ in 0..2 {
        page(&core, &search("a"), None).await;
        core.library().wait(MINUTE);
    }
    page(&core, &search("b"), None).await;
    assert_eq!(site.asked(), 2);
    for _ in 0..2 {
        core.creator("fake", "c".into()).await.unwrap();
        core.creator_videos("fake", "c".into(), None).await.unwrap();
        core.comments("fake", "v".into(), None).await.unwrap();
    }
    assert_eq!(site.asked(), 3);
}

#[tokio::test]
async fn playing_always_asks() {
    let (core, site) = core();
    for _ in 0..2 {
        core.video("fake", "v".into()).await.unwrap_err();
    }
    assert_eq!(site.asked(), 2);
}

#[tokio::test]
async fn the_pages_of_a_list_belong_together() {
    let (core, site) = core();
    let creator =
        |cursor: Option<&str>| core.creator_videos("fake", "c".into(), cursor.map(Into::into));
    creator(None).await.unwrap();
    core.library().wait(50 * MINUTE);
    creator(Some("more")).await.unwrap();
    // Not older than its first page.
    core.library().wait(11 * MINUTE);
    creator(Some("more")).await.unwrap();
    assert_eq!(site.asked(), 3);
    // Without a first page, it isn't kept.
    creator(Some("more")).await.unwrap();
    assert_eq!(site.asked(), 1);

    creator(None).await.unwrap();
    creator(Some("more")).await.unwrap();
    let what = What::Creator { site: "fake".into(), id: "c".into(), name: String::new() };
    core.ask_again(&what);
    creator(None).await.unwrap();
    creator(Some("more")).await.unwrap();
    assert_eq!(site.asked(), 4);
}

#[tokio::test]
async fn failures_and_empty_pages_are_not_kept() {
    let (core, site) = core();
    let request = || PageRequest { site: "fake".into(), cursor: None };
    *site.fails.lock().unwrap() = true;
    core.page(&What::Home(HomeSection::Recommended), request()).await.unwrap_err();
    *site.fails.lock().unwrap() = false;
    *site.empty.lock().unwrap() = true;
    core.page(&What::Home(HomeSection::Recommended), request()).await.unwrap();
    core.page(&What::Home(HomeSection::Recommended), request()).await.unwrap();
    assert_eq!(site.asked(), 3);
}

#[tokio::test]
async fn incognito_reads_and_keeps_nothing() {
    let (core, site) = core();
    let library = core.library();
    library.set_incognito(true).unwrap();
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    // The answer comes after leaving.
    let notify = Arc::new(Notify::new());
    *site.wait.lock().unwrap() = Some(notify.clone());
    let late = core.page(
        &What::Home(HomeSection::Recommended),
        PageRequest { site: "fake".into(), cursor: None },
    );
    library.set_incognito(false).unwrap();
    notify.notify_one();
    late.await.unwrap();
    *site.wait.lock().unwrap() = None;
    assert_eq!(site.asked(), 2);
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    assert_eq!(site.asked(), 1);
    library.set_incognito(true).unwrap();
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    assert_eq!(site.asked(), 1);
}

#[tokio::test]
async fn logging_in_or_out_forgets_the_answers() {
    let (core, site) = core();
    let library = core.library();
    let account = Account { name: "me".into(), premium: false };
    let log_in = || {
        let login = Login { site: "fake".into(), account: account.clone() };
        library.log_in(&login, &Secret::Cookies(vec![], Engine::Firefox)).unwrap();
    };
    let log_out = || library.log_out("fake").unwrap();
    let changes: [&dyn Fn(); 2] = [&log_in, &log_out];
    for change in changes {
        core.ask_again(&What::Home(HomeSection::Recommended));
        page(&core, &What::Home(HomeSection::Recommended), None).await;
        change();
        page(&core, &What::Home(HomeSection::Recommended), None).await;
        assert_eq!(site.asked(), 2);

        // Also an answer that was on its way.
        core.ask_again(&What::Home(HomeSection::Recommended));
        let notify = Arc::new(Notify::new());
        *site.wait.lock().unwrap() = Some(notify.clone());
        let late = core.page(
            &What::Home(HomeSection::Recommended),
            PageRequest { site: "fake".into(), cursor: None },
        );
        change();
        notify.notify_one();
        late.await.unwrap();
        *site.wait.lock().unwrap() = None;
        page(&core, &What::Home(HomeSection::Recommended), None).await;
        assert_eq!(site.asked(), 2);
    }
}

#[tokio::test]
async fn another_plugin_is_asked_again() {
    let (core, site) = core();
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    site.build.store(5, Relaxed);
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    page(&core, &What::Home(HomeSection::Recommended), None).await;
    assert_eq!(site.asked(), 2);
}

#[tokio::test]
async fn deleting_the_history_deletes_the_answers() {
    let (core, site) = core();
    let library = core.library();
    let comments = || core.comments("fake", "v".into(), None);
    page(&core, &search("a"), None).await;
    comments().await.unwrap();
    library.forget("fake", "v").unwrap();
    page(&core, &search("a"), None).await;
    comments().await.unwrap();
    assert_eq!(site.asked(), 3);
    library.clear_history().unwrap();
    page(&core, &search("a"), None).await;
    assert_eq!(site.asked(), 1);

    // The comments would say what someone watched.
    library.change_settings(|settings| settings.history_paused = true).unwrap();
    comments().await.unwrap();
    comments().await.unwrap();
    assert_eq!(site.asked(), 2);
}

fn files(folder: &Path) -> Vec<u8> {
    let files = std::fs::read_dir(folder).unwrap();
    files.flat_map(|file| std::fs::read(file.unwrap().path()).unwrap()).collect()
}

#[tokio::test]
async fn stays_after_a_restart_without_ip_addresses() {
    let folder = tempfile::tempdir().unwrap();
    let open = || core_in(Library::open(&folder.path().join("library.db")).unwrap());
    let (core, _) = open();
    page(&core, &search("needle"), None).await;
    drop(core);
    let (core, site) = open();
    page(&core, &search("needle"), None).await;
    assert_eq!(site.asked(), 0);
    let has =
        |words: &str| files(folder.path()).windows(words.len()).any(|w| w == words.as_bytes());
    assert!(has("needle") && !has("192.0.2.1"));
    core.library().clear_history().unwrap();
    assert!(!has("needle"));
}

#[test]
fn finds_ip_addresses() {
    for url in [
        "https://a.com/x?ip=192.0.2.1",
        "https://a.com/x,192.0.2.1,1/b.mp4",
        "https://a.com/x?ip=2001:db8::1&b",
        "https://a.com/x?ip=2001%3Adb8%3A%3A1",
        "https://192.0.2.1/x",
    ] {
        assert!(has_ip(url), "{url}");
    }
    for url in ["https://a.com/202612/12/a.jpg/plain/rs:fit:320:180?hdnea=st=1~exp=2&v=1.2.3", "a"]
    {
        assert!(!has_ip(url), "{url}");
    }
}
