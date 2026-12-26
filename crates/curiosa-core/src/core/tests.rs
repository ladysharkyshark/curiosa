use std::sync::Mutex;

use super::*;
use crate::testing::item;
use crate::types::{CreatorItem, Error, Features, Info, VideoItem};

/// A site with one creator, whose videos can change.
struct Fake {
    info: Info,
    videos: Mutex<Vec<VideoItem>>,
    fails: Mutex<bool>,
}

fn creator() -> SiteCreator {
    let item = CreatorItem { id: "c".into(), name: "C".into(), avatar: None };
    SiteCreator { site: "fake".into(), item }
}

impl Site for Fake {
    fn info(&self) -> &Info {
        &self.info
    }

    fn creator_videos(&self, _: String, _: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async {
            if *self.fails.lock().unwrap() {
                return Err(CallError::TimedOut);
            }
            Ok(VideoPage { items: self.videos.lock().unwrap().clone(), next: None })
        })
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(async move {
            let mut item = item(&id);
            item.thumbnail = Some("fresh".into());
            if id == "gone" {
                return Err(Error::NotFound.into());
            }
            Ok(Video {
                item,
                url: String::new(),
                description: None,
                performers: vec![],
                tags: vec![],
                related: vec![],
                media: Err(Error::PremiumRequired),
            })
        })
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        Box::pin(async move {
            if *self.fails.lock().unwrap() {
                return Err(RequestError::TimedOut);
            }
            if url == "fresh" { Ok(b"picture".into()) } else { Err(RequestError::Status(403)) }
        })
    }
}

fn fake_info() -> Info {
    Info {
        id: "fake".into(),
        name: "Fake".into(),
        site_hosts: vec![],
        media_hosts: vec![],
        login_values: vec![],
        features: Features::HOME | Features::CREATORS,
        sorts: vec![],
        filters: vec![],
    }
}

fn core_with(info: Info) -> (Core, Arc<Fake>) {
    let site = Arc::new(Fake { info, videos: Mutex::default(), fails: Mutex::default() });
    (Core::with_sites(vec![site.clone()], Library::in_memory().unwrap()), site)
}

fn core() -> (Core, Arc<Fake>) {
    core_with(fake_info())
}

#[tokio::test]
async fn finds_new_videos_of_subscriptions() {
    let (core, site) = core();
    let library = core.library();
    library.subscribe(&creator()).unwrap();
    *site.videos.lock().unwrap() = vec![item("2"), item("1")];
    assert_eq!(core.check_subscriptions(Duration::ZERO).await.unwrap().new, 0);
    site.videos.lock().unwrap().insert(0, item("3"));
    // It was checked just now.
    let checked = core.check_subscriptions(Duration::from_secs(60)).await.unwrap();
    assert_eq!(checked.new, 0);
    assert_eq!(core.check_subscriptions(Duration::ZERO).await.unwrap().new, 1);

    *site.fails.lock().unwrap() = true;
    let checked = core.check_subscriptions(Duration::ZERO).await.unwrap();
    assert_eq!(checked.failed[0].0, creator());
    library.set_incognito(true).unwrap();
    let checked = core.check_subscriptions(Duration::ZERO).await;
    assert!(matches!(checked, Err(LibraryError::Incognito)));
}

#[tokio::test]
async fn keeps_pictures_and_renews_their_addresses() {
    let (core, site) = core();
    let library = core.library();
    let mut video = SiteVideo { site: "fake".into(), item: item("1") };
    video.item.thumbnail = Some("expired".into());
    // Only for videos of the library, because it costs another request.
    assert_eq!(core.thumbnail(&video).await, Err(RequestError::Status(403)));
    library.open_video(&video).unwrap();
    assert_eq!(core.thumbnail(&video).await.unwrap(), b"picture");
    *site.fails.lock().unwrap() = true;
    assert_eq!(core.thumbnail(&video).await.unwrap(), b"picture");
    library.clear_history().unwrap();
    assert_eq!(core.thumbnail(&video).await, Err(RequestError::TimedOut));
}

#[tokio::test]
async fn notices_that_a_video_is_gone() {
    let (core, _) = core();
    let video = SiteVideo { site: "fake".into(), item: item("gone") };
    core.library().open_video(&video).unwrap();
    assert!(!core.library().history("", None).unwrap().rows[0].gone);
    assert!(core.video("fake", "gone".into()).await.is_err());
    assert!(core.library().history("", None).unwrap().rows[0].gone);
}

#[tokio::test]
async fn sites_can_be_turned_off() {
    let (core, _) = core();
    assert_eq!(core.feed(What::Home).more().len(), 1);
    core.library().change_settings(|settings| settings.sites_off = vec!["fake".into()]).unwrap();
    assert!(core.feed(What::Home).more().is_empty());
    let error = core.video("missing", "1".into()).await.unwrap_err();
    assert!(matches!(error, CallError::NoPlugin));
    assert_eq!((core.site_name("fake"), core.site_name("missing")), ("Fake", "missing"));
}

#[tokio::test]
async fn sites_can_need_an_account() {
    let info = Info { features: Features::all(), ..fake_info() };
    let (core, _) = core_with(info);
    assert!(core.feed(What::Home).more().is_empty());
    let error = core.video("fake", "1".into()).await.unwrap_err();
    assert!(matches!(error, CallError::LoggedOut));
}
