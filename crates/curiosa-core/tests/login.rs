//! Logins, with a plugin and a made-up site.

mod common;

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use curiosa_core::types::{Header, RequestError};
use curiosa_core::{
    CallError, Cookie, Core, Engine, Fetch, Library, LibraryError, LoginError, Request, Response,
    Runtime,
};

/// Knows who is logged in from the cookies, and replaces one of them each time.
#[derive(Default)]
struct Fake {
    session: Mutex<u32>,
    /// How often its other cookie came back.
    returned: Mutex<u32>,
}

impl Fetch for Fake {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            let mut session = self.session.lock().unwrap();
            let sent = request.cookies.header(&request.url);
            let fine = request.cookies.engine() == Engine::Firefox
                && sent.contains("user=7")
                && sent.contains(&format!("session={session}"));
            *self.returned.lock().unwrap() += u32::from(sent.contains("section=2"));
            if fine {
                *session += 1;
                let cookie = format!("session={session}; Path=/; Domain=example.com; Secure");
                request.cookies.receive(&request.url, &cookie);
                request.cookies.receive(&request.url, "section=2; Path=/");
            }
            let body = if fine { "Ann" } else { "nobody" };
            let headers = vec![Header { name: "X-Other".into(), value: "1".into() }];
            Ok(Response {
                status: 200,
                headers,
                body: body.as_bytes().to_vec().into(),
                ..Response::default()
            })
        })
    }
}

fn cookie(name: &str, value: &str, domain: &str) -> Cookie {
    Cookie {
        name: name.into(),
        value: value.into(),
        domain: domain.into(),
        host_only: false,
        path: "/".into(),
        expires: None,
    }
}

fn login() -> Vec<Cookie> {
    vec![
        cookie("user", "7", "example.com"),
        cookie("session", "0", "example.com"),
        cookie("elsewhere", "1", "other.test"),
    ]
}

async fn core(library: Library) -> (Core, Arc<Fake>) {
    let runtime = Runtime::new().unwrap();
    let wasm = common::build("test-plugin", "test-plugin");
    let site = Arc::<Fake>::default();
    let plugin = runtime.load(wasm, site.clone()).await.unwrap();
    (Core::with_sites(vec![Arc::new(plugin)], library), site)
}

#[tokio::test]
async fn keeps_a_login_that_the_site_accepts() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("library.db");
    let (core, site) = core(Library::open(&file).unwrap()).await;
    assert!(matches!(core.site_subscriptions("test", None).await, Err(CallError::LoggedOut)));
    let wrong = vec![cookie("user", "7", "example.com"), cookie("session", "9", "example.com")];
    assert!(matches!(
        core.log_in("test", wrong, Engine::Firefox).await,
        Err(LoginError::NotLoggedIn)
    ));
    let other = vec![cookie("user", "7", "other.test")];
    assert!(matches!(
        core.log_in("test", other, Engine::Firefox).await,
        Err(LoginError::NotLoggedIn)
    ));
    assert!(!core.is_logged_in("test"));

    // The plugin only sees the cookie that it named, and one of its requests has none.
    let account = core.log_in("test", login(), Engine::Firefox).await.unwrap();
    assert_eq!(account.name, r#"Ann true [Some("7"), None] nobody"#);
    assert_eq!(core.library().logins().unwrap()[0].account, account);

    // The site has replaced the session, and does it again each time.
    for _ in 0..3 {
        assert_eq!(core.account("test").await.unwrap(), account);
    }
    // A browser would send the site's other cookies too. The app starts with those of the login.
    assert_eq!(*site.returned.lock().unwrap(), 2);
    assert!(!core.library().export().unwrap().contains("session"));

    let copied = core.copy_subscriptions("test").await.unwrap();
    assert_eq!((copied.new, copied.missing), (3, vec!["channels".to_owned()]));
    assert_eq!(core.copy_subscriptions("test").await.unwrap().new, 0);
    assert!(core.library().is_subscribed("test", "c").unwrap());

    core.library().set_incognito(true).unwrap();
    assert!(!core.is_logged_in("test"));
    let error = core.log_in("test", login(), Engine::Firefox).await;
    assert!(matches!(error, Err(LoginError::Library(LibraryError::Incognito))));
    core.library().log_out("test").unwrap();
    core.library().set_incognito(false).unwrap();
    assert!(!core.is_logged_in("test"));
    assert!(core.library().logins().unwrap().is_empty());
}

#[tokio::test]
async fn says_when_a_login_stops_working() {
    let (core, site) = core(Library::in_memory().unwrap()).await;
    core.log_in("test", login(), Engine::Firefox).await.unwrap();
    // Such as by logging out everywhere.
    *site.session.lock().unwrap() += 1;
    assert!(matches!(core.account("test").await, Err(CallError::LoginExpired)));
}
