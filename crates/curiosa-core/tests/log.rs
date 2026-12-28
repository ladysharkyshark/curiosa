//! What the log says about plugins, and what it leaves out.

#[path = "common/capture.rs"]
mod capture;
mod common;

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::types::{Header, Query, RequestError};
use curiosa_core::{Cookie, Cookies, Engine, Fetch, Plugin, Request, Response, Runtime};
use log::LevelFilter;

struct Fake;

impl Fetch for Fake {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        let header = |name: &str, value: &str| Header { name: name.into(), value: value.into() };
        Box::pin(async move {
            Ok(match request.url.path() {
                "/slow" => std::future::pending().await,
                "/login" => Response { status: 200, ..Response::default() },
                "/users/ann" => Response {
                    status: 302,
                    headers: vec![header("Location", "/login?from=ann")],
                    ..Response::default()
                },
                "/account" => Response {
                    status: 200,
                    headers: vec![header("Set-Cookie", "session=new-secret")],
                    body: b"Ann".to_vec().into(),
                    ..Response::default()
                },
                _ => Response {
                    status: 403,
                    headers: vec![header("Retry-After", "60"), header("X-Secret", "secret")],
                    ..Response::default()
                },
            })
        })
    }
}

async fn search(plugin: &Plugin, text: &str) -> Vec<String> {
    let query = Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    };
    let search = plugin.search(query, None);
    let _ = tokio::time::timeout(Duration::from_millis(500), search).await;
    lines()
}

/// The new messages, without what is different each time: the number of the call, and the time.
fn lines() -> Vec<String> {
    let line = |line: String| {
        let line = line.strip_suffix(" s").and_then(|line| line.rsplit_once(", ")).map_or_else(
            || line.clone(),
            |(line, seconds)| {
                assert!(seconds.parse::<f32>().is_ok(), "{seconds}");
                line.to_owned()
            },
        );
        let (start, rest) = line.split_once('#').unwrap();
        start.to_owned() + rest.trim_start_matches(|c: char| c.is_ascii_digit())
    };
    capture::take().into_iter().map(line).collect()
}

/// One test, because there is only one log.
#[tokio::test]
async fn logs_what_plugins_do() {
    let wasm = common::build("test-plugin", "test-plugin");
    let plugin = Runtime::new().unwrap().load(wasm, Arc::new(Fake)).await.unwrap();

    capture::start(LevelFilter::Debug);
    assert_eq!(
        search(&plugin, "log").await,
        [
            "DEBUG curiosa_plugin::test  search",
            "DEBUG curiosa_plugin::test  two\n    lines",
            "WARN curiosa_plugin::test  a warning",
            "DEBUG curiosa_plugin::test  search: 1 videos, the last page",
        ]
    );
    let refused = search(&plugin, "https://www.example.com/users/ann/videos?page=2&token=a").await;
    assert_eq!(
        refused[1..],
        [
            "DEBUG curiosa_plugin::test .1 GET www.example.com/users/*/videos?page=2&token: 403, retry-after: 60, 0 kB",
            "DEBUG curiosa_plugin::test .1 refused; signs: ; headers: Retry-After X-Secret; scripts: ; forms: 0, frames: 0; title: ; words:",
            "DEBUG curiosa_plugin::test  search: failed: RequestError::Status(403)",
        ]
    );
    let moved = search(&plugin, "https://www.example.com/users/ann").await;
    let expected = "DEBUG curiosa_plugin::test .1 GET www.example.com/users/*: 200 from www.example.com/login?from, 0 kB";
    assert_eq!(moved[1], expected);
    let stopped = search(&plugin, "https://www.example.com/slow").await;
    assert!(stopped[1].ends_with(".1 GET www.example.com/*: stopped before there was an answer"));
    assert!(stopped[2].ends_with(" search: stopped before there was an answer"), "{stopped:?}");
    let elsewhere = search(&plugin, "https://evil.test/ann").await;
    assert!(elsewhere[1].ends_with(": not allowed: evil.test/*"), "{elsewhere:?}");
    let crashed = search(&plugin, "panic").await;
    assert!(crashed[1].starts_with("ERROR") && crashed[1].contains("on purpose"), "{crashed:?}");
    // The start, 1000 messages, one that says it's enough, and the end.
    assert_eq!(search(&plugin, "log forever").await.len(), 1003);

    // The plugin logs what it sees of the login.
    let cookie = |name: &str, value: &str| Cookie {
        name: name.into(),
        value: value.into(),
        domain: "example.com".into(),
        host_only: false,
        path: "/".into(),
        expires: None,
    };
    let login = [cookie("user", "ann-1234"), cookie("session", "old-secret")];
    let account = plugin.logged_in(Cookies::of(&login, Engine::Firefox)).account().await.unwrap();
    assert!(account.name.contains("ann-1234"));
    let lines = lines().join("\n");
    assert!(lines.contains(" get_account with a login\n") && lines.contains("(secret)"), "{lines}");
    assert!(!lines.contains("1234") && !lines.contains("-secret"), "{lines}");

    capture::start(LevelFilter::Info);
    assert_eq!(search(&plugin, "log").await, ["WARN curiosa_plugin::test  a warning"]);
    capture::start(LevelFilter::Off);
    assert!(search(&plugin, "log").await.is_empty());
}
