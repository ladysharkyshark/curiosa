use std::sync::Mutex;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::time::Instant;

use super::*;
use crate::testing::item;
use crate::types::{Account, CreatorItem, Error, Features, HomeSection, Info, VideoItem};
use crate::{Checked, Cookie, Engine, Look};

/// A site with one creator, whose videos can change.
struct Fake {
    info: Info,
    videos: Mutex<Vec<VideoItem>>,
    fails: Mutex<bool>,
    /// What everyone gets instead of videos.
    error: Mutex<Option<Error>>,
    asked: Mutex<Vec<(String, Instant)>>,
    /// The new videos of everyone, or why there are none.
    feed: Mutex<Result<Vec<VideoItem>, Error>>,
}

fn creator() -> SiteCreator {
    let item = CreatorItem { id: "c".into(), name: "C".into(), avatar: None, ai: false };
    SiteCreator { site: "fake".into(), item }
}

/// The same, for someone who is logged in.
struct LoggedIn(Fake);

impl Site for Arc<LoggedIn> {
    fn info(&self) -> &Info {
        self.0.info()
    }

    fn creator_videos(&self, id: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        self.0.creator_videos(id, cursor)
    }

    fn logged_in(&self, _: Cookies) -> Option<Arc<dyn Site>> {
        Some(Arc::new(self.clone()))
    }

    fn account(&self) -> Answer<'_, Account> {
        Box::pin(async { Ok(Account { name: "Ann".into(), premium: false }) })
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(async move {
            let ticket = Some(format!("ticket {id}"));
            let video = self.0.video(id).await?;
            Ok(Video { liked: Some(false), view_ticket: ticket, ..video })
        })
    }

    fn report_view(&self, video: String, ticket: Option<String>) -> Answer<'_, ()> {
        Box::pin(async move {
            let what = format!("view {video}, {ticket:?}");
            self.0.asked.lock().unwrap().push((what, Instant::now()));
            Ok(())
        })
    }

    fn set_liked(&self, _: String, _: bool) -> Answer<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    /// Two videos on a page.
    fn watch_history(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async move {
            let number: usize = cursor.map_or(0, |cursor| cursor.parse().unwrap());
            self.0.asked.lock().unwrap().push((format!("history {number}"), Instant::now()));
            let all = self.0.videos.lock().unwrap();
            let items: Vec<_> = all.iter().skip(2 * number).take(2).cloned().collect();
            let next = (all.len() > 2 * number + 2).then(|| (number + 1).to_string());
            Ok(VideoPage { items, next })
        })
    }

    fn new_videos(&self, _: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async {
            self.0.asked.lock().unwrap().push(("feed".into(), Instant::now()));
            let items = self.0.feed.lock().unwrap().clone()?;
            Ok(VideoPage { items, next: None })
        })
    }
}

impl Site for Fake {
    fn info(&self) -> &Info {
        &self.info
    }

    fn creator_videos(&self, id: String, _: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((id, Instant::now()));
            if let Some(error) = &*self.error.lock().unwrap() {
                return Err(error.clone().into());
            }
            if *self.fails.lock().unwrap() {
                return Err(CallError::TimedOut);
            }
            Ok(VideoPage { items: self.videos.lock().unwrap().clone(), next: None })
        })
    }

    /// Three videos on a page, and an end that is far away.
    fn ai_videos(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async move {
            let number: usize = cursor.map_or(0, |cursor| cursor.parse().unwrap());
            self.asked.lock().unwrap().push((format!("ai {number}"), Instant::now()));
            if let Some(error) = &*self.error.lock().unwrap() {
                return Err(error.clone().into());
            }
            let all = self.videos.lock().unwrap();
            let items = all.iter().skip(3 * number).take(3);
            let items = items.map(|item| VideoItem { ai: true, ..item.clone() }).collect();
            Ok(VideoPage { items, next: Some((number + 1).to_string()) })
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
                liked: None,
                view_ticket: None,
                niches: vec![],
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
        version: 1,
        site_hosts: vec![],
        media_hosts: vec![],
        login_values: vec![],
        login_addresses: vec![],
        token_page: None,
        settings: vec![],
        features: Features::RECOMMENDED | Features::CREATORS,
        sorts: vec![],
        filters: vec![],
    }
}

fn fake(info: Info) -> Fake {
    Fake {
        info,
        videos: Mutex::default(),
        fails: Mutex::default(),
        error: Mutex::default(),
        asked: Mutex::default(),
        feed: Mutex::new(Ok(vec![])),
    }
}

fn core_with(info: Info) -> (Core, Arc<Fake>) {
    let site = Arc::new(fake(info));
    (Core::with_sites(vec![site.clone()], Library::in_memory().unwrap()), site)
}

fn core() -> (Core, Arc<Fake>) {
    core_with(fake_info())
}

fn cookie() -> Cookie {
    Cookie {
        name: "a".into(),
        value: "1".into(),
        domain: "example.com".into(),
        host_only: false,
        path: "/".into(),
        expires: None,
    }
}

/// A site with this feature, and someone who is logged in.
async fn logged_in(feature: Features) -> (Core, Arc<LoggedIn>) {
    let features = Features::CREATORS | Features::ACCOUNT | feature;
    let info = Info { features, site_hosts: vec!["example.com".into()], ..fake_info() };
    let site = Arc::new(LoggedIn(fake(info)));
    let core = Core::with_sites(vec![Arc::new(site.clone())], Library::in_memory().unwrap());
    core.log_in("fake", vec![cookie()], Engine::Firefox).await.unwrap();
    (core, site)
}

#[tokio::test]
async fn forgets_the_cookies_after_logging_out() {
    let (core, _) = logged_in(Features::SUBSCRIPTIONS).await;
    let kept = || core.0.cookies.lock().unwrap().len();
    assert!(core.login("fake").is_some());
    assert_eq!(kept(), 1);
    core.library().log_out("fake").unwrap();
    assert!(core.login("fake").is_none());
    assert_eq!(kept(), 0);
}

/// Everything that a check finds. Tokio's clock skips the waiting, and the library's has to move too.
async fn check(core: &Core, age: Duration) -> Vec<Checked> {
    core.library().wait(Duration::from_secs(2));
    core.check_subscriptions(age).unwrap().collect().await
}

fn follow(core: &Core, ids: &[&str]) {
    for id in ids {
        let mut creator = creator();
        creator.item.id = (*id).into();
        core.library().subscribe(&creator).unwrap();
    }
}

impl Fake {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap()).into_iter().map(|(id, _)| id).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn finds_new_videos_of_subscriptions() {
    let (core, site) = core();
    let library = core.library();
    library.subscribe(&creator()).unwrap();
    *site.videos.lock().unwrap() = vec![item("2"), item("1")];
    assert!(matches!(check(&core, Duration::ZERO).await[..], [Checked { result: Ok(0), .. }]));
    site.videos.lock().unwrap().insert(0, item("3"));
    // It was checked just now.
    assert!(check(&core, Duration::from_secs(60)).await.is_empty());
    assert!(matches!(check(&core, Duration::ZERO).await[..], [Checked { result: Ok(1), .. }]));

    *site.fails.lock().unwrap() = true;
    let checked = check(&core, Duration::ZERO).await;
    assert!(checked[0].result.is_err() && checked[0].what == Look::Creator(creator()));
    library.set_incognito(true).unwrap();
    let checked = core.check_subscriptions(Duration::ZERO);
    assert!(matches!(checked, Err(LibraryError::Incognito)));
}

#[tokio::test(start_paused = true)]
async fn creators_of_a_site_that_is_only_in_shorts_are_not_in_the_subscriptions() {
    let shorts = Features::SHORTS | Features::CREATOR_SHORTS | Features::CREATORS;
    for (features, only_in_shorts) in [(shorts, true), (shorts | Features::SEARCH, false)] {
        let (core, site) = core_with(Info { features, ..fake_info() });
        let library = core.library();
        follow(&core, &["a"]);
        // An earlier version looked for them.
        let creator = library.subscriptions().unwrap().remove(0).creator;
        library.checked(&creator, &[item("1")]).unwrap();
        library.checked(&creator, &[item("2"), item("1")]).unwrap();
        assert_eq!(library.new_videos(None, None).unwrap().rows.len(), 1);

        check(&core, Duration::ZERO).await;
        assert_eq!(site.asked().is_empty(), only_in_shorts);
        assert_eq!(core.followed_creators().unwrap().is_empty(), only_in_shorts);
        assert_eq!(library.new_videos(None, None).unwrap().rows.is_empty(), only_in_shorts);
        assert!(library.is_subscribed("fake", "a").unwrap());
    }
}

#[tokio::test(start_paused = true)]
async fn checks_one_creator_at_a_time_and_after_what_someone_opens() {
    let (core, site) = core();
    follow(&core, &["a", "b", "c"]);
    let mut checks = core.check_subscriptions(Duration::ZERO).unwrap();
    checks.next().await.unwrap();
    // The check that runs already goes on, also with whoever is new.
    follow(&core, &["d"]);
    assert!(check(&core, Duration::from_secs(60)).await.is_empty());
    tokio::time::sleep(Duration::from_secs(9)).await;
    core.creator_videos("fake", "opened".into(), None).await.unwrap();
    while let Some(checked) = checks.next().await {
        checked.result.unwrap();
    }
    let asked = std::mem::take(&mut *site.asked.lock().unwrap());
    let times: Vec<_> = asked.windows(2).map(|two| (two[1].1 - two[0].1).as_secs()).collect();
    assert_eq!(asked.len(), 5);
    assert_eq!(asked[1].0, "opened");
    assert_eq!(times, [9, 5, 10, 10]);
}

/// It used to go on forever if the check began and ended in the same millisecond of a new second.
#[tokio::test(start_paused = true)]
async fn checks_a_creator_only_once() {
    let (core, site) = core();
    follow(&core, &["a", "b"]);
    core.library().wait_for_whole_second();
    let checks = core.check_subscriptions(Duration::ZERO).unwrap();
    assert_eq!(checks.take(3).count().await, 2);
    assert_eq!(site.asked(), ["a", "b"]);
}

#[tokio::test(start_paused = true)]
async fn leaves_a_site_alone_that_refuses() {
    const HOUR: Duration = Duration::from_secs(60 * 60);
    let (core, site) = core();
    let library = core.library();
    follow(&core, &["a", "b"]);
    *site.error.lock().unwrap() = Some(Error::Request(RequestError::Status(403)));
    assert_eq!(check(&core, Duration::ZERO).await.len(), 1);
    assert!(check(&core, Duration::ZERO).await.is_empty());
    assert_eq!(site.asked(), ["a"]);
    // What someone opens still goes out, and doesn't make the break longer.
    core.creator_videos("fake", "a".into(), None).await.unwrap_err();
    assert_eq!(site.asked(), ["a"]);
    library.wait(HOUR);
    assert!(library.break_until("fake").unwrap().is_none());
    // The next one is longer.
    assert_eq!(check(&core, Duration::ZERO).await.len(), 1);
    library.wait(HOUR);
    assert!(library.break_until("fake").unwrap().is_some());
    library.wait(HOUR);
    *site.error.lock().unwrap() = None;
    assert_eq!(check(&core, Duration::ZERO).await.len(), 2);

    // After an answer, it begins with a short one again. Also if someone opens something.
    *site.error.lock().unwrap() = Some(Error::Blocked(crate::types::Block::Challenge));
    core.creator_videos("fake", "a".into(), None).await.unwrap_err();
    assert!(library.break_until("fake").unwrap().is_some());
    library.wait(HOUR);
    assert!(library.break_until("fake").unwrap().is_none());
}

#[tokio::test(start_paused = true)]
async fn reads_one_list_instead_of_asking_for_everyone() {
    const HOUR: Duration = Duration::from_secs(60 * 60);
    let (core, site) = logged_in(Features::NEW_VIDEOS).await;
    let site = &site.0;
    // Without subscriptions, there is nothing to look for.
    assert!(check(&core, HOUR).await.is_empty());
    let creators = ["a", "b"].map(|id| {
        let mut creator = creator();
        creator.item.id = id.into();
        creator
    });
    core.library().subscribe_from_account(&creators).unwrap();
    // The first time, everyone is asked once, with more time in between.
    check(&core, HOUR).await;
    let asked = std::mem::take(&mut *site.asked.lock().unwrap());
    assert_eq!(asked.iter().map(|(id, _)| &**id).collect::<Vec<_>>(), ["feed", "a", "b"]);
    assert_eq!((asked[2].1 - asked[1].1).as_secs(), 60);

    let video = VideoItem { creator: Some(creators[0].item.clone()), ..item("1") };
    *site.feed.lock().unwrap() = Ok(vec![video]);
    core.library().wait(HOUR);
    *site.videos.lock().unwrap() = vec![item("0")];
    core.creator_videos("fake", "a".into(), None).await.unwrap();
    core.creator_videos("fake", "a".into(), None).await.unwrap();
    assert_eq!(site.asked(), ["a"]);
    let checked = check(&core, HOUR).await;
    assert!(matches!(checked[..], [Checked { what: Look::NewVideos, result: Ok(1), .. }]));
    assert_eq!(site.asked(), ["feed"]);
    // The page of the creator that was kept doesn't have the new video.
    core.creator_videos("fake", "a".into(), None).await.unwrap();
    assert_eq!(site.asked(), ["a"]);

    // A week later. That creators are refused doesn't stop the list.
    core.library().wait(HOUR * 24 * 8);
    *site.error.lock().unwrap() = Some(Error::Request(RequestError::Status(403)));
    check(&core, HOUR).await;
    assert_eq!(site.asked(), ["feed", "a"]);
    core.library().wait(Duration::from_secs(60 * 50));
    check(&core, Duration::from_secs(60 * 30)).await;
    assert_eq!(site.asked(), ["feed"]);
    // But once that is refused too, nothing is asked during the break.
    *site.feed.lock().unwrap() = Err(Error::Request(RequestError::Status(403)));
    core.library().wait(HOUR);
    check(&core, HOUR / 2).await;
    assert_eq!(site.asked(), ["feed"]);
    core.library().wait(HOUR / 2);
    check(&core, Duration::ZERO).await;
    assert!(site.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn marks_what_someone_watched_on_the_site() {
    const HOUR: Duration = Duration::from_secs(60 * 60);
    let (core, site) = logged_in(Features::WATCH_HISTORY).await;
    let site = &site.0;
    let has = |id: &str| {
        let video = SiteVideo { site: "fake".into(), item: item(id) };
        core.library().seen().unwrap().has(&video)
    };
    *site.videos.lock().unwrap() = ["5", "4", "3", "2", "1"].map(item).to_vec();
    let checked = check(&core, HOUR).await;
    assert!(matches!(checked[..], [Checked { what: Look::WatchHistory, result: Ok(5), .. }]));
    assert_eq!(site.asked(), ["history 0", "history 1", "history 2"]);
    assert!(has("5") && has("1") && !has("6"));
    // It's only a mark.
    assert!(core.library().history("", None).unwrap().rows.is_empty());
    assert!(check(&core, HOUR).await.is_empty());

    // An old one comes first again, and there are more new ones than fit on the page.
    *site.videos.lock().unwrap() = ["2", "7", "6", "5", "4", "3", "1"].map(item).to_vec();
    core.library().wait(HOUR);
    let checked = check(&core, HOUR).await;
    assert!(matches!(checked[..], [Checked { result: Ok(2), .. }]));
    assert_eq!(site.asked(), ["history 0", "history 1"]);
    assert!(has("7") && has("6"));

    core.library().log_out("fake").unwrap();
    assert!(!has("5"));
    assert!(check(&core, Duration::ZERO).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn reads_which_videos_are_ai_once_a_day() {
    const HOUR: Duration = Duration::from_secs(60 * 60);
    let features = fake_info().features | Features::AI_VIDEOS;
    let (core, site) = core_with(Info { features, ..fake_info() });
    let videos = |ids: std::ops::Range<u32>| ids.rev().map(|id| item(&id.to_string())).collect();
    let is_ai = |id: &str| core.library().is_ai(&SiteVideo { site: "fake".into(), item: item(id) });
    // Nobody has to follow anyone or log in. The first time, it goes far back, but not to the end.
    *site.videos.lock().unwrap() = videos(0..60);
    let checked = check(&core, HOUR).await;
    assert!(matches!(checked[..], [Checked { what: Look::AiVideos, result: Ok(30), .. }]));
    assert_eq!(site.asked().len(), 10);
    assert!(is_ai("59") && is_ai("30") && !is_ai("29"));

    // Later only as far as it is new, and not more often than once a day.
    *site.videos.lock().unwrap() = videos(0..64);
    core.library().wait(23 * HOUR);
    assert!(check(&core, Duration::ZERO).await.is_empty());
    core.library().wait(HOUR);
    assert!(matches!(check(&core, HOUR).await[..], [Checked { result: Ok(4), .. }]));
    assert_eq!(site.asked(), ["ai 0", "ai 1", "ai 2"]);

    // A refusal ends it, and starts a break.
    *site.error.lock().unwrap() = Some(Error::Request(RequestError::Status(403)));
    core.library().wait(24 * HOUR);
    assert_eq!(check(&core, HOUR).await.len(), 1);
    assert!(check(&core, HOUR).await.is_empty());
    assert_eq!(site.asked().len(), 1);
    // Without the setting, there is no reason to ask.
    *site.error.lock().unwrap() = None;
    core.library().wait(48 * HOUR);
    core.library().change_settings(|settings| settings.hide_ai = false).unwrap();
    assert!(check(&core, HOUR).await.is_empty());
}

#[tokio::test]
async fn remembers_what_a_page_says_about_ai() {
    let (core, site) = core();
    *site.videos.lock().unwrap() = vec![VideoItem { ai: true, ..item("1") }, item("2")];
    let what = What::Creator { site: "fake".into(), id: "a".into(), name: "A".into() };
    for from_library in [false, true] {
        let mut feed = core.feed(what.clone());
        for request in feed.more() {
            let page = core.page(&what, request).await.map_err(Arc::new);
            feed.loaded("fake", page, true);
        }
        assert_eq!(site.asked().is_empty(), from_library);
        assert_eq!((feed.videos().len(), feed.hidden()), (1, 1));
    }
    // Another list that says nothing about it.
    assert!(core.library().is_ai(&SiteVideo { site: "fake".into(), item: item("1") }));
    // Its page does, and there it isn't marked.
    core.video("fake", "1".into()).await.unwrap();
    assert!(!core.library().is_ai(&SiteVideo { site: "fake".into(), item: item("1") }));
}

#[tokio::test(start_paused = true)]
async fn goes_on_after_a_creator_that_is_gone() {
    let (core, site) = core();
    follow(&core, &["a", "b"]);
    *site.error.lock().unwrap() = Some(Error::NotFound);
    assert_eq!(check(&core, Duration::ZERO).await.len(), 2);
    // They have had their turn.
    assert!(check(&core, Duration::from_secs(60)).await.is_empty());
    // That a creator has no list is not worth telling.
    *site.error.lock().unwrap() = Some(Error::Unsupported);
    site.asked();
    assert!(check(&core, Duration::ZERO).await.is_empty());
    assert_eq!(site.asked().len(), 2);
    // Without network, no other will work.
    *site.error.lock().unwrap() = Some(Error::Request(RequestError::TimedOut));
    assert_eq!(check(&core, Duration::ZERO).await.len(), 1);
    assert!(core.library().break_until("fake").unwrap().is_none());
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

/// A site that must not be asked for a video with someone's login.
struct Watching {
    fake: Fake,
    login: bool,
}

impl Site for Watching {
    fn info(&self) -> &Info {
        &self.fake.info
    }

    fn logged_in(&self, _: Cookies) -> Option<Arc<dyn Site>> {
        Some(Arc::new(Self { fake: fake(self.fake.info.clone()), login: true }))
    }

    fn account(&self) -> Answer<'_, Account> {
        Box::pin(async { Ok(Account { name: "Ann".into(), premium: false }) })
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        assert!(!self.login, "the site could count it as watched");
        self.fake.video(id)
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        self.fake.image(url)
    }
}

#[tokio::test]
async fn renews_pictures_without_the_login() {
    let info =
        Info { features: Features::ACCOUNT, site_hosts: vec!["example.com".into()], ..fake_info() };
    let site = Arc::new(Watching { fake: fake(info), login: false });
    let core = Core::with_sites(vec![site], Library::in_memory().unwrap());
    core.log_in("fake", vec![cookie()], Engine::Firefox).await.unwrap();
    let mut video = SiteVideo { site: "fake".into(), item: item("1") };
    video.item.thumbnail = Some("expired".into());
    core.library().open_video(&video).unwrap();
    assert_eq!(core.thumbnail(&video).await.unwrap(), b"picture");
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
    assert_eq!(core.feed(What::Home(HomeSection::Recommended)).more().len(), 1);
    // The site doesn't say that it has this.
    assert!(core.feed(What::Home(HomeSection::Popular)).more().is_empty());
    core.library().change_settings(|settings| settings.sites_off = vec!["fake".into()]).unwrap();
    assert!(core.feed(What::Home(HomeSection::Recommended)).more().is_empty());
    let error = core.video("missing", "1".into()).await.unwrap_err();
    assert!(matches!(error, CallError::NoPlugin));
    assert_eq!([core.site_name("fake"), core.site_name("missing")], ["Fake", "missing"]);
}

#[tokio::test]
async fn sites_can_need_an_account() {
    let info = Info { features: Features::all(), ..fake_info() };
    let (core, _) = core_with(info);
    assert!(core.feed(What::Home(HomeSection::Recommended)).more().is_empty());
    let error = core.video("fake", "1".into()).await.unwrap_err();
    assert!(matches!(error, CallError::LoggedOut));
}

#[tokio::test(start_paused = true)]
async fn a_page_is_never_older_than_the_last_check() {
    let (core, site) = core();
    follow(&core, &["a"]);
    core.creator_videos("fake", "a".into(), None).await.unwrap();
    *site.videos.lock().unwrap() = vec![item("1")];
    // Checks always ask.
    check(&core, Duration::ZERO).await;
    assert_eq!(site.asked(), ["a", "a"]);
    let page = core.creator_videos("fake", "a".into(), None).await.unwrap();
    assert_eq!(page.items, [item("1")]);
    assert!(site.asked().is_empty());
}

/// A site that knows how many videos it has.
struct Counted(Fake);

impl Site for Arc<Counted> {
    fn info(&self) -> &Info {
        self.0.info()
    }

    fn home(&self, _: HomeSection, _: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(async {
            if *self.0.fails.lock().unwrap() {
                return Err(CallError::TimedOut);
            }
            Ok(VideoPage { items: vec![item("1")], next: None })
        })
    }

    /// Never answers if there are no videos.
    fn library_size(&self) -> Answer<'_, u64> {
        Box::pin(async {
            self.0.asked.lock().unwrap().push(("size".into(), Instant::now()));
            if *self.0.fails.lock().unwrap() {
                return Err(CallError::TimedOut);
            }
            let size = self.0.videos.lock().unwrap().len();
            if size == 0 { std::future::pending().await } else { Ok(size as u64) }
        })
    }
}

#[tokio::test(start_paused = true)]
async fn asks_once_how_many_videos_a_site_has() {
    let info = Info { features: Features::RECOMMENDED | Features::LIBRARY_SIZE, ..fake_info() };
    let site = Arc::new(Counted(fake(info)));
    let library = Library::in_memory().unwrap();
    let start = || Core::with_sites(vec![Arc::new(site.clone())], library.clone());
    let core = start();
    let what = What::Home(HomeSection::Recommended);
    let request = || PageRequest { site: "fake".into(), cursor: None };

    // Without network, it says nothing about the site.
    *site.0.fails.lock().unwrap() = true;
    assert!(core.page(&what, request()).await.is_err());
    assert!(!library.asked_for_size("fake", 1));
    *site.0.fails.lock().unwrap() = false;
    site.0.videos.lock().unwrap().extend([item("1"), item("2")]);
    core.page(&what, request()).await.unwrap();
    assert_eq!((library.size("fake"), site.0.asked().len()), (Some(2), 2));
    core.page(&what, request()).await.unwrap();
    assert!(site.0.asked().is_empty());

    // It is in the library after a restart.
    library.set_size("fake", 0, None);
    start().page(&what, request()).await.unwrap();
    assert_eq!((library.size("fake"), site.0.asked().len()), (Some(2), 0));

    // The list doesn't wait for it for long, and not again.
    library.ask_again(None, &Question::Size).unwrap();
    library.set_size("fake", 0, None);
    site.0.videos.lock().unwrap().clear();
    for asked in [1, 0] {
        core.page(&what, request()).await.unwrap();
        assert_eq!((library.size("fake"), site.0.asked().len()), (None, asked));
    }
}

#[tokio::test]
async fn reports_a_view_with_the_ticket_of_the_video() {
    let (core, site) = logged_in(Features::REPORT_VIEW).await;
    let view = async || {
        core.viewed("fake", "1");
        tokio::time::sleep(Duration::from_millis(50)).await;
        site.0.asked()
    };
    let video = core.video("fake", "1".into()).await.unwrap();
    assert_eq!(video.view_ticket, None, "the apps don't need it");
    assert!(view().await.is_empty(), "nobody turned it on");
    let on = |settings: &mut crate::Settings| settings.send_watched = vec!["fake".into()];
    core.library().change_settings(on).unwrap();
    assert_eq!(view().await, [r#"view 1, Some("ticket 1")"#]);
    assert_eq!(view().await, ["view 1, None"], "each is for one visit");
    core.library().change_settings(|settings| settings.history_paused = true).unwrap();
    assert!(view().await.is_empty());
}

#[tokio::test]
async fn remembers_a_like_until_the_site_says_more() {
    let (core, _) = logged_in(Features::SET_LIKED).await;
    let on = |settings: &mut crate::Settings| settings.send_likes = vec!["fake".into()];
    core.library().change_settings(on).unwrap();
    let before = core.video("fake", "1".into()).await.unwrap();
    assert_eq!(core.is_liked("fake", &before), Some(false));
    core.set_liked("fake", "1", true).await.unwrap();
    // Such as when someone goes back to a short that was loaded before.
    assert_eq!(core.is_liked("fake", &before), Some(true));
    let now = core.video("fake", "1".into()).await.unwrap();
    assert_eq!(core.is_liked("fake", &now), Some(false));
}

#[test]
fn finds_addresses_in_a_text() {
    let found = |text| addresses(text).collect::<Vec<_>>();
    assert_eq!(found("https://a.test/watch?v=1&b"), ["https://a.test/watch?v=1&b"]);
    assert_eq!(found("A title\n\nhttp://a.test/1."), ["https://a.test/1"]);
    assert_eq!(
        found("Look (https://a.test/1), https://b.test/2!"),
        ["https://a.test/1", "https://b.test/2"]
    );
    assert!(found("nothing: here").is_empty());
}
