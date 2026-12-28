//! What happens when a plugin misbehaves.

mod common;

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use curiosa_core::types::{
    Block, Error, Header, HomeSection, Link, Query, RequestError, VideoPage,
};
use curiosa_core::{
    CallError, Cookies, Core, Fetch, Library, LoadError, Plugin, Request, Response, Runtime, Setup,
};

/// Answers without network, and counts.
#[derive(Default)]
struct Fake {
    running: AtomicUsize,
    most: AtomicUsize,
    all: AtomicUsize,
}

impl Fetch for Fake {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            self.all.fetch_add(1, Relaxed);
            self.most.fetch_max(self.running.fetch_add(1, Relaxed) + 1, Relaxed);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.running.fetch_sub(1, Relaxed);
            let header =
                |name: &str, value: &str| Header { name: name.into(), value: value.into() };
            let to = |url| Response {
                status: 302,
                headers: vec![header("Location", url)],
                ..Response::default()
            };
            Ok(match request.url.path() {
                "/moved" => to("/new"),
                "/away" => to("https://evil.test/"),
                "/forever" => to("/forever"),
                "/gone" => Response { status: 404, ..Response::default() },
                "/picture-for-the-site" => {
                    let referer = request.headers.iter().find(|header| header.name == "referer");
                    let fine = referer.is_some_and(|h| h.value == "https://www.example.com/");
                    Response { status: if fine { 200 } else { 403 }, ..Response::default() }
                }
                "/slow" => std::future::pending().await,
                _ => Response {
                    status: 200,
                    headers: vec![header("Set-Cookie", "secret=1"), header("X-Other", "1")],
                    body: b"x".to_vec().into(),
                    ..Response::default()
                },
            })
        })
    }
}

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());
static WASM: LazyLock<Vec<u8>> = LazyLock::new(|| common::build("test-plugin", "test-plugin"));

async fn load() -> (Plugin, Arc<Fake>) {
    let fake = Arc::<Fake>::default();
    (RUNTIME.load(WASM.clone(), fake.clone()).await.unwrap(), fake)
}

async fn search(plugin: &Plugin, text: &str) -> Result<VideoPage, CallError> {
    let query = Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    };
    plugin.search(query, Some("next".into())).await
}

async fn title(plugin: &Plugin, text: &str) -> String {
    search(plugin, text).await.unwrap().items.remove(0).title
}

fn not_allowed<T>(result: Result<T, CallError>) -> bool {
    matches!(result, Err(CallError::Site(Error::Request(RequestError::NotAllowed(_)))))
}

#[tokio::test]
async fn returns_what_the_plugin_says() {
    let (plugin, _) = load().await;
    assert_eq!(plugin.info().id, "test");
    let link = plugin.parse_url("https://www.example.com/watch/7").await.unwrap();
    assert!(matches!(link, Some(Link::Video(id)) if id == "7"));
    assert!(plugin.parse_url("https://other.test/").await.unwrap().is_none());
    let error = search(&plugin, "error").await;
    assert!(matches!(error, Err(CallError::Site(Error::Blocked(Block::AgeCheck)))));
    let error = plugin.home(HomeSection::Popular, None).await;
    assert!(matches!(error, Err(CallError::Site(Error::Unsupported))));
}

#[tokio::test]
async fn keeps_nothing_between_calls() {
    let (plugin, _) = load().await;
    assert_eq!(title(&plugin, "count calls").await, "0");
    assert_eq!(title(&plugin, "count calls").await, "0");
}

#[tokio::test]
async fn keeps_what_a_plugin_remembers_but_not_from_a_login() {
    let (plugin, _) = load().await;
    let logged_in = plugin.logged_in(Cookies::default());
    title(&logged_in, "remember").await;
    assert_eq!(title(&plugin, "recall").await, "");
    assert_eq!(title(&logged_in, "recall").await, "a value", "the login has its own");
    let other = plugin.logged_in(Cookies::default());
    assert_eq!(title(&other, "recall").await, "");
    title(&plugin, "remember").await;
    assert_eq!(title(&plugin, "recall").await, "a value");
    assert_eq!(title(&plugin.with_settings(&Default::default()), "recall").await, "a value");
    assert_eq!(title(&other, "recall").await, "");
    title(&plugin, "remember too much").await;
    assert_eq!(title(&plugin, "recall").await, "", "the old value is gone too");
    title(&plugin, "remember briefly").await;
    assert_eq!(title(&plugin, "recall").await, "");
}

#[tokio::test]
async fn sends_requests_at_the_same_time() {
    let (plugin, fake) = load().await;
    assert_eq!(title(&plugin, "two at once").await, "xx");
    assert_eq!(fake.most.load(Relaxed), 2);
}

#[tokio::test]
async fn only_reaches_its_hosts() {
    let (plugin, fake) = load().await;
    for url in ["https://evil.test/", "http://www.example.com/", "file:///etc/passwd", "nonsense"] {
        assert!(not_allowed(search(&plugin, url).await), "{url}");
    }
    assert_eq!(fake.all.load(Relaxed), 0);

    let moved = title(&plugin, "https://www.example.com/moved").await;
    assert_eq!(moved, "https://www.example.com/new");
    assert_eq!(fake.all.load(Relaxed), 2);
    assert!(not_allowed(search(&plugin, "https://www.example.com/away").await));
    assert_eq!(fake.all.load(Relaxed), 3);
    assert!(search(&plugin, "https://www.example.com/forever").await.is_err());
    let gone = search(&plugin, "https://www.example.com/gone").await;
    assert!(matches!(gone, Err(CallError::Site(Error::NotFound))));
}

#[tokio::test]
async fn cannot_send_data_away_in_other_addresses() {
    let (plugin, _) = load().await;
    let row = search(&plugin, "leak").await.unwrap().items.remove(0);
    assert_eq!(row.thumbnail, None);
    assert!(row.preview.is_some());
}

#[tokio::test]
async fn can_only_set_its_own_cookies() {
    let (plugin, _) = load().await;
    assert!(not_allowed(search(&plugin, "cookie").await));
    assert_eq!(title(&plugin, "headers").await, "X-Other");
    assert!(search(&plugin, "set cookie").await.is_ok());
    assert!(not_allowed(search(&plugin, "set cookie elsewhere").await));
    assert!(not_allowed(search(&plugin, "set cookie attribute").await));
}

#[tokio::test]
async fn cannot_send_requests_forever() {
    let (plugin, fake) = load().await;
    assert!(not_allowed(search(&plugin, "many").await));
    assert_eq!(fake.all.load(Relaxed), 50);
}

#[tokio::test]
async fn survives_crashes() {
    let (plugin, _) = load().await;
    assert!(matches!(search(&plugin, "panic").await, Err(CallError::Crashed(_))));
    assert!(matches!(search(&plugin, "memory").await, Err(CallError::TooMuchMemory)));
    assert!(search(&plugin, "https://www.example.com/").await.is_ok());
}

#[tokio::test]
async fn stops_endless_loops_without_blocking_others() {
    let (plugin, _) = load().await;
    // The test runs on one thread, so this only works if the loop lets go of it.
    let (endless, other) = tokio::join!(search(&plugin, "loop"), async {
        let start = std::time::Instant::now();
        search(&plugin, "https://www.example.com/").await.unwrap();
        start.elapsed()
    });
    assert!(matches!(endless, Err(CallError::TooMuchWork)));
    assert!(other < Duration::from_secs(1), "{other:?}");
}

#[tokio::test]
async fn can_be_cancelled() {
    let (plugin, fake) = load().await;
    let call = search(&plugin, "https://www.example.com/slow");
    assert!(tokio::time::timeout(Duration::from_millis(200), call).await.is_err());
    assert_eq!(fake.all.load(Relaxed), 1);
}

#[tokio::test]
async fn refuses_files_that_are_not_plugins() {
    for wasm in [b"".as_slice(), b"\0asm\x01\0\0\0", b"\0asm\x0d\0\x01\0"] {
        let result = RUNTIME.load(wasm.into(), Arc::<Fake>::default()).await;
        assert!(matches!(result, Err(LoadError::Incompatible(_))));
    }
}

#[tokio::test]
async fn one_broken_file_does_not_stop_the_rest() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(first.path().join("broken.wasm"), "nonsense").unwrap();
    std::fs::write(first.path().join("test.wasm"), &*WASM).unwrap();
    std::fs::write(first.path().join("readme.txt"), "").unwrap();
    std::fs::write(second.path().join("newer.wasm"), &*WASM).unwrap();
    let setup = Setup {
        bundled: Some(first.path().into()),
        own: Some(second.path().into()),
        installed: Some("/does/not/exist".into()),
        ..Setup::default()
    };
    let core = Core::load(setup, Library::in_memory().unwrap()).await.unwrap();
    assert_eq!(core.sites().len(), 1);
    assert_eq!(core.site("test").unwrap().info().name, "Test");
    assert_eq!(core.failed().len(), 1);
}

#[tokio::test]
async fn images_only_come_from_media_hosts() {
    let (plugin, fake) = load().await;
    assert!(plugin.image("https://a.examplecdn.com/1.jpg").await.is_ok());
    let gone = plugin.image("https://a.examplecdn.com/gone").await;
    assert_eq!(gone, Err(RequestError::Status(404)));
    let evil = plugin.image("https://evil.test/1.jpg").await;
    assert!(matches!(evil, Err(RequestError::NotAllowed(_))));
    assert_eq!(fake.all.load(Relaxed), 2);
}

/// PornHub's picture servers refuse others.
#[tokio::test]
async fn images_say_which_site_shows_them() {
    let (plugin, _) = load().await;
    let picture = plugin.image("https://a.examplecdn.com/picture-for-the-site").await;
    assert_eq!(picture, Ok(vec![]));
}

/// The app runs calls as tasks of their own.
#[tokio::test]
async fn calls_can_move_between_threads() {
    let (plugin, _) = load().await;
    let plugin = Arc::new(plugin);
    let task = tokio::spawn(async move { title(&plugin, "two at once").await });
    assert_eq!(task.await.unwrap(), "xx");
}
