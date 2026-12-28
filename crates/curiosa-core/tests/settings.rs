//! The settings of plugins, with a made-up server that someone enters.

mod common {
    #[path = "../common/mod.rs"]
    mod build;
    #[allow(dead_code)]
    #[path = "../common/repo.rs"]
    pub mod repo;
    pub use build::build;
}

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::repo::plugin;
use curiosa_core::types::{
    CreatorItem, Error, Header, HomeSection, Niche, Query, RequestError, VideoItem,
};
use curiosa_core::{
    CallError, Core, Fetch, Library, LoginError, PageRequest, Request, Response, Runtime, Search,
    SettingError, SettingValue, SiteCreator, SiteNiche, What,
};

const HOME: &str = "https://192.0.2.1:8443";

/// Every server of the world, which all know the same token.
#[derive(Default)]
struct Net(Mutex<Vec<(String, Option<String>)>>);

impl Net {
    /// The addresses that were asked for since the last time, and their logins.
    fn asked(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl Fetch for Net {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            let login = request.cookies.authorization(&request.url);
            let fine = login.as_deref() == Some("Bearer s3cret");
            self.0.lock().unwrap().push((request.url.to_string(), login));
            Ok(match request.url.path() {
                "/me" if fine => {
                    Response { status: 200, body: b"Ann".to_vec().into(), ..Default::default() }
                }
                "/me" => Response { status: 401, ..Default::default() },
                "/a" => {
                    Response { status: 200, body: b"fine".to_vec().into(), ..Default::default() }
                }
                _ => {
                    let value = "https://192.0.2.1:9999/".into();
                    let headers = vec![Header { name: "Location".into(), value }];
                    Response { status: 302, headers, ..Default::default() }
                }
            })
        })
    }
}

async fn core(id: &str, library: Library) -> (Core, Arc<Net>) {
    let net = Arc::<Net>::default();
    let runtime = Runtime::new().unwrap();
    let plugin = runtime.load(plugin(id, 1, ("", "media.test")), net.clone()).await.unwrap();
    (Core::with_sites(vec![Arc::new(plugin)], library), net)
}

async fn search(core: &Core, site: &str, text: &str) -> Result<VideoItem, CallError> {
    let query = Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    };
    let page = core.site(site).unwrap().search(query, None).await?;
    Ok(page.items.into_iter().next().unwrap())
}

fn server(address: &str) -> Option<SettingValue> {
    Some(SettingValue::Server(address.into()))
}

#[tokio::test]
async fn gives_checked_values_to_the_plugin() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("library.db");
    let (core, _) = self::core("test", Library::open(&file).unwrap()).await;
    let settings = core.plugin_settings("test");
    let names: Vec<_> = settings.iter().map(|setting| setting.setting.name.as_str()).collect();
    assert_eq!(names, ["Loud", "Per page", "Greeting", "Order"]);
    let defaults = r#"false 24 "" Newest"#;
    assert_eq!(search(&core, "test", "settings").await.unwrap().title, defaults);

    let mut changes = core.plugin_changes();
    let set = |id, value| core.change_plugin_setting("test", id, Some(value));
    set("loud", SettingValue::Toggle(true)).unwrap();
    changes.next().await;
    set("per_page", SettingValue::Number(50)).unwrap();
    set("greeting", SettingValue::Text("hi".into())).unwrap();
    set("order", SettingValue::Choice("most_viewed".into())).unwrap();
    let error = set("per_page", SettingValue::Number(500)).unwrap_err();
    assert!(matches!(error, SettingError::Number { min: 10, max: 100 }));
    assert!(set("order", SettingValue::Choice("loudest".into())).is_err());
    assert!(set("server", SettingValue::Server(HOME.into())).is_err());

    let changed = r#"true 50 "hi" MostViewed"#;
    assert_eq!(search(&core, "test", "settings").await.unwrap().title, changed);
    // Also after a restart.
    let (core, _) = self::core("test", Library::open(&file).unwrap()).await;
    assert_eq!(search(&core, "test", "settings").await.unwrap().title, changed);
    assert!(!core.library().export().unwrap().contains("greeting"));

    core.library().set_incognito(true).unwrap();
    for id in ["loud", "per_page", "greeting", "order"] {
        core.change_plugin_setting("test", id, None).unwrap();
    }
    assert_eq!(search(&core, "test", "settings").await.unwrap().title, defaults);
    core.library().set_incognito(false).unwrap();
    assert_eq!(search(&core, "test", "settings").await.unwrap().title, changed);
}

#[tokio::test]
async fn reaches_only_the_server_that_someone_entered() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    // Nothing works before that, and nobody is asked.
    assert!(core.needs_server("server"));
    assert!(matches!(search(&core, "server", "server").await, Err(CallError::NoServer)));
    assert_eq!(core.find("https://www.example.com/watch/1".into()).await.unwrap(), None);
    assert!(core.feed(What::Home(HomeSection::Recommended)).more().is_empty());
    assert!(net.asked().is_empty());

    let http = core.change_plugin_setting("server", "server", server("http://192.0.2.1:8443"));
    assert!(matches!(http, Err(SettingError::NotHttps)));
    core.change_plugin_setting("server", "server", server("192.0.2.1:8443/login")).unwrap();
    assert!(!core.needs_server("server"));
    let video = search(&core, "server", "server").await.unwrap();
    assert_eq!(video.title, "fine");
    assert_eq!(video.thumbnail, Some(format!("{HOME}/a.png")));
    assert_eq!(video.preview, None);
    assert_eq!(net.asked(), [(format!("{HOME}/a"), None)]);

    for url in ["https://192.0.2.1/", "https://192.0.2.1:8444/", "https://192.0.2.2:8443/"] {
        let result = search(&core, "server", url).await;
        let refused = CallError::Site(Error::Request(RequestError::NotAllowed(url.into())));
        assert_eq!(result.unwrap_err().to_string(), refused.to_string());
        assert!(net.asked().is_empty());
    }
    // It redirects to another port.
    assert!(search(&core, "server", &format!("{HOME}/moved")).await.is_err());
    assert_eq!(net.asked().len(), 1);
}

#[tokio::test]
async fn other_settings_need_another_answer() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    let asked = async || {
        let search = Search { words: "server".into(), ..Default::default() };
        let page = core.page(&What::Search(search), request("server")).await.unwrap();
        assert!(page.items[0].thumbnail.is_some());
        net.asked().len()
    };
    core.change_plugin_setting("server", "server", server(HOME)).unwrap();
    assert_eq!((asked().await, asked().await), (1, 0));
    core.change_plugin_setting("server", "loud", Some(SettingValue::Toggle(true))).unwrap();
    assert_eq!((asked().await, asked().await), (1, 0));
}

fn request(site: &str) -> PageRequest {
    PageRequest { site: site.into(), cursor: None }
}

#[tokio::test]
async fn logs_in_with_a_token() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    let error = core.log_in_with_token("server", "s3cret").await;
    assert!(matches!(error, Err(LoginError::Site(CallError::NoServer))));
    core.change_plugin_setting("server", "server", server(HOME)).unwrap();
    assert_eq!(core.token_page("server"), Some(format!("{HOME}/tokens")));
    for wrong in ["", "wrong", "s3c ret", "s3cret\r\nHost: a"] {
        let error = core.log_in_with_token("server", wrong).await;
        assert!(matches!(error, Err(LoginError::NotLoggedIn)), "{wrong:?}");
    }
    let account = core.log_in_with_token("server", " s3cret\n").await.unwrap();
    // The plugin knows that there is a login, but the server gets it from us.
    assert_eq!((account.name.as_str(), account.premium), ("Ann", true));
    assert_eq!(core.account("server").await.unwrap(), account);
    assert!(!core.library().export().unwrap().contains("s3cret"));

    net.asked();
    let result = core.account("server").await;
    assert!(result.is_ok());
    assert_eq!(net.asked(), [(format!("{HOME}/me"), Some("Bearer s3cret".into()))]);

    // The same server again changes nothing, and another one doesn't get the token.
    core.change_plugin_setting("server", "server", server(&format!("{HOME}/"))).unwrap();
    assert!(core.is_logged_in("server"));
    core.library().set_incognito(true).unwrap();
    core.change_plugin_setting("server", "server", server("https://other.test")).unwrap();
    core.library().set_incognito(false).unwrap();
    assert!(core.is_logged_in("server"));
    core.change_plugin_setting("server", "server", server("https://other.test")).unwrap();
    assert!(!core.is_logged_in("server"));
    assert!(core.library().logins().unwrap().is_empty());
}

/// Someone's own server has their pictures and videos behind the login too.
#[tokio::test]
async fn pictures_and_streams_get_the_login() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    core.change_plugin_setting("server", "server", server(HOME)).unwrap();
    let picture = format!("{HOME}/a");
    core.image("server", picture.clone()).await.unwrap();
    assert_eq!(net.asked(), [(picture.clone(), None)]);
    assert_eq!(core.media_authorization("server", &picture), None);

    core.log_in_with_token("server", "s3cret").await.unwrap();
    net.asked();
    let login = Some("Bearer s3cret".to_owned());
    core.image("server", picture.clone()).await.unwrap();
    assert_eq!(net.asked(), [(picture.clone(), login.clone())]);
    assert_eq!(core.media_authorization("server", &picture), login);
    // Media can also come from here.
    let elsewhere = "https://media.test/a".to_owned();
    core.image("server", elsewhere.clone()).await.unwrap();
    assert_eq!(net.asked(), [(elsewhere.clone(), None)]);
    assert_eq!(core.media_authorization("server", &elsewhere), None);

    core.library().set_incognito(true).unwrap();
    assert_eq!(core.media_authorization("server", &picture), None);
}

#[tokio::test]
async fn sends_only_what_someone_turned_on() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    core.change_plugin_setting("server", "server", server(HOME)).unwrap();
    core.log_in_with_token("server", "s3cret").await.unwrap();
    net.asked();
    let watch = async |position, stopped| {
        let time = Duration::from_secs;
        core.watched_to("server", "1", time(position), Some(time(600)), stopped).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        net.asked().into_iter().map(|(url, _)| url).collect::<Vec<_>>()
    };
    let ann = CreatorItem { id: "ann".into(), name: "Ann".into(), avatar: None, ai: false };
    let ann = SiteCreator { site: "server".into(), item: ann };
    let follow = async |follow| core.subscribe(&ann, follow).unwrap().await.unwrap();
    assert!(watch(10, true).await.is_empty());
    assert!(core.set_liked("server", "1", true).await.is_err());
    follow(true).await;
    assert!(net.asked().is_empty());

    let on = |settings: &mut curiosa_core::Settings| {
        settings.send_watched = vec!["server".into()];
        settings.send_likes = vec!["server".into()];
        settings.send_subscriptions = vec!["server".into()];
    };
    core.library().change_settings(on).unwrap();
    assert_eq!(watch(20, false).await, [format!("{HOME}/a?watched-1=20/600")]);
    // Too soon, but the end always counts.
    assert!(watch(25, false).await.is_empty());
    assert_eq!(watch(26, true).await, [format!("{HOME}/a?watched-1=26/600")]);
    core.set_liked("server", "1", false).await.unwrap();
    let login = Some("Bearer s3cret".to_owned());
    assert_eq!(net.asked(), [(format!("{HOME}/a?like-1=false"), login.clone())]);
    follow(false).await;
    assert_eq!(net.asked(), [(format!("{HOME}/a?follow-ann=false"), login.clone())]);
    follow(true).await;
    assert_eq!(net.asked(), [(format!("{HOME}/a?follow-ann=true"), login.clone())]);
    let slow = Niche {
        id: "slow".into(),
        name: "Slow".into(),
        description: None,
        picture: None,
        members: None,
        videos: None,
    };
    let slow = SiteNiche { site: "server".into(), item: slow };
    core.follow_niche(&slow, true).unwrap().await.unwrap();
    assert!(core.library().follows_niche("server", "slow").unwrap());
    assert_eq!(net.asked(), [(format!("{HOME}/a?niche-slow=true"), login)]);
    // Only what is still true when it is sent.
    let late = core.subscribe(&ann, false).unwrap();
    core.library().subscribe(&ann).unwrap();
    late.await.unwrap();
    assert!(net.asked().is_empty());

    core.library().change_settings(|settings| settings.history_paused = true).unwrap();
    assert!(watch(30, true).await.is_empty());
    core.library().change_settings(|settings| settings.history_paused = false).unwrap();
    core.library().set_incognito(true).unwrap();
    assert!(watch(40, true).await.is_empty());
    assert!(core.set_liked("server", "1", true).await.is_err());
    follow(false).await;
    assert!(net.asked().is_empty());
    core.library().set_incognito(false).unwrap();
    core.library().log_out("server").unwrap();
    assert!(watch(50, true).await.is_empty() && net.asked().is_empty());
}

#[tokio::test]
async fn a_plugin_can_not_send_a_login_of_its_own_with_a_token() {
    let (core, net) = core("server", Library::in_memory().unwrap()).await;
    core.change_plugin_setting("server", "server", server(HOME)).unwrap();
    core.log_in_with_token("server", "s3cret").await.unwrap();
    net.asked();
    let search = Search { words: "authorization".into(), ..Default::default() };
    assert!(core.search("server", &search, None).await.is_err());
    assert!(net.asked().is_empty());
}
