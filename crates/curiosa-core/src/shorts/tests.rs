use std::sync::Mutex;

use super::*;
use crate::testing::{item, niche};
use crate::types::{
    CreatorItem, Error, Features, Info, Protocol, Quality, Short, ShortsSource, Stream, VideoItem,
};
use crate::{Library, Site, SiteCreator};

/// A site with 8 shorts on a page. Those of `quick` have their streams in the list.
struct Fake {
    info: Info,
    quick: bool,
    /// The videos that it was asked for.
    asked: Mutex<Vec<String>>,
    refuses: Mutex<bool>,
}

fn media(url: &str) -> Media {
    let stream = Stream {
        url: url.into(),
        protocol: Protocol::File,
        quality: Quality::Height(1080),
        codec: None,
        headers: vec![],
    };
    Media { streams: vec![stream], subtitles: vec![], intro: None }
}

impl Site for Arc<Fake> {
    fn info(&self) -> &Info {
        &self.info
    }

    fn shorts(&self, _: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        Box::pin(async move {
            let page: u32 = cursor.map_or(0, |cursor| cursor.parse().unwrap());
            let short = |number: u32| Short {
                liked: Some(number == 1),
                view_ticket: Some(format!("ticket {number}")),
                item: item(&format!("{}{number}", self.info.id)),
                url: "address".into(),
                media: self.quick.then(|| media("from the list")),
                niches: vec![],
            };
            let items = (page * 8..page * 8 + 8).map(short).collect();
            Ok(ShortPage { items, next: Some((page + 1).to_string()) })
        })
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(id.clone());
            if *self.refuses.lock().unwrap() {
                return Err(Error::NotFound.into());
            }
            Ok(Video {
                // The page of one of them says that it is AI.
                item: VideoItem { ai: id == "slow3", ..item(&id) },
                url: "address".into(),
                description: None,
                performers: vec![],
                tags: vec![],
                related: vec![],
                liked: None,
                view_ticket: None,
                niches: vec![],
                media: Ok(media("from the video")),
            })
        })
    }
}

fn site(id: &str, quick: bool) -> Arc<Fake> {
    let info = Info {
        id: id.into(),
        name: id.into(),
        version: 1,
        site_hosts: vec![],
        media_hosts: vec![],
        login_values: vec![],
        login_addresses: vec![],
        token_page: None,
        settings: vec![],
        features: Features::SHORTS,
        sorts: vec![],
        filters: vec![],
    };
    Arc::new(Fake { info, quick, asked: Mutex::default(), refuses: Mutex::default() })
}

fn core(sites: &[&Arc<Fake>]) -> Core {
    let sites = sites.iter().map(|site| Arc::new(Arc::clone(site)) as _).collect();
    Core::with_sites(sites, Library::in_memory().unwrap())
}

/// Does what an app does, until there is nothing more to do. Returns the IDs of what it asked for.
async fn work(core: &Core, shorts: &mut Shorts) -> Vec<String> {
    let mut asked = vec![];
    loop {
        for request in shorts.pages() {
            let site = request.site.clone();
            let page = core.page(&What::Shorts, request).await;
            shorts.page_loaded(&site, page.map_err(Arc::new));
        }
        let Some(video) = shorts.wanted() else { return asked };
        assert!(shorts.wanted().is_none(), "only one at a time");
        asked.push(video.item.id.clone());
        let result = core.short(&video).await;
        shorts.loaded(&video, result.map(Arc::new).map_err(Arc::new));
    }
}

fn id(shorts: &Shorts) -> &str {
    &shorts.current().unwrap().item.id
}

fn stream(shorts: &Shorts) -> &str {
    let details = shorts.details(shorts.current().unwrap());
    let Some(ShortDetails::Ready(video)) = details else { panic!("{details:?}") };
    &video.media.as_ref().unwrap().streams[0].url
}

#[tokio::test(start_paused = true)]
async fn loads_only_the_next_one_ahead_and_more_pages_in_time() {
    let slow = site("slow", false);
    let core = core(&[&slow]);
    let mut shorts = Shorts::new(&core);
    assert_eq!(work(&core, &mut shorts).await, ["slow0", "slow1"]);
    assert!(!shorts.go(false), "there is nothing before the first one");
    assert!(shorts.go(true));
    assert_eq!((id(&shorts), stream(&shorts)), ("slow1", "from the video"));
    assert_eq!(work(&core, &mut shorts).await, ["slow2"]);
    // It just had the one before.
    assert!(shorts.go(false));
    assert!(work(&core, &mut shorts).await.is_empty());
    for _ in 0..20 {
        assert!(shorts.go(true));
        work(&core, &mut shorts).await;
    }
}

#[tokio::test(start_paused = true)]
async fn streams_from_the_list_are_used_once() {
    let quick = site("quick", true);
    let core = core(&[&quick]);
    let mut shorts = Shorts::new(&core);
    work(&core, &mut shorts).await;
    assert_eq!(stream(&shorts), "from the list");
    assert!(quick.asked.lock().unwrap().is_empty());
    // They didn't work, so this has to ask the site.
    shorts.retry();
    work(&core, &mut shorts).await;
    assert_eq!(stream(&shorts), "from the video");
    assert_eq!(*quick.asked.lock().unwrap(), ["quick0"]);
}

#[tokio::test(start_paused = true)]
async fn asks_nothing_ahead_after_a_failure() {
    let slow = site("slow", false);
    let core = core(&[&slow]);
    let mut shorts = Shorts::new(&core);
    *slow.refuses.lock().unwrap() = true;
    assert_eq!(work(&core, &mut shorts).await, ["slow0"]);
    let details = shorts.details(shorts.current().unwrap());
    assert!(matches!(details, Some(ShortDetails::Failed(_))));
    // Someone who goes on wants to see that one.
    shorts.go(true);
    assert_eq!(work(&core, &mut shorts).await, ["slow1"]);
    *slow.refuses.lock().unwrap() = false;
    shorts.retry();
    assert_eq!(work(&core, &mut shorts).await, ["slow1", "slow2"]);
}

#[tokio::test(start_paused = true)]
async fn someone_who_swipes_past_costs_no_request() {
    let slow = site("slow", false);
    let core = core(&[&slow]);
    let mut shorts = Shorts::new(&core);
    for request in shorts.pages() {
        let page = core.page(&What::Shorts, request).await;
        shorts.page_loaded("slow", page.map_err(Arc::new));
    }
    let first = shorts.wanted().unwrap();
    let call = tokio::time::timeout(Duration::from_millis(100), core.short(&first));
    assert!(call.await.is_err());
    shorts.canceled(&first);
    assert!(shorts.go(true));
    assert_eq!(work(&core, &mut shorts).await, ["slow1", "slow2"]);
    assert_eq!(*slow.asked.lock().unwrap(), ["slow1", "slow2"]);
}

#[tokio::test(start_paused = true)]
async fn hides_one_that_turns_out_to_be_ai() {
    let slow = site("slow", false);
    let core = core(&[&slow]);
    let mut shorts = Shorts::new(&core);
    for _ in 0..3 {
        work(&core, &mut shorts).await;
        shorts.go(true);
    }
    // It was loaded ahead, and was gone before someone got there.
    assert_eq!(id(&shorts), "slow4");
    assert_eq!(shorts.feed().hidden(), 1);
}

#[tokio::test(start_paused = true)]
async fn mixes_the_sites_and_never_moves_what_is_visible() {
    let (quick, slow) = (site("quick", true), site("slow", false));
    let core = core(&[&quick, &slow]);
    let mut shorts = Shorts::new(&core);
    let mut pages = shorts.pages().into_iter();
    let first = pages.next().unwrap();
    let page = core.page(&What::Shorts, first).await;
    shorts.page_loaded("quick", page.map_err(Arc::new));
    assert_eq!(id(&shorts), "quick0");
    let page = core.page(&What::Shorts, pages.next().unwrap()).await;
    shorts.page_loaded("slow", page.map_err(Arc::new));
    assert_eq!(id(&shorts), "quick0");
    let sites: HashSet<_> = shorts.feed().videos().iter().map(|video| &video.site).collect();
    assert_eq!(sites.len(), 2);
}

/// A site whose shorts are named after where they are from.
struct Niches {
    info: Info,
    asked: Mutex<Vec<ShortsSource>>,
}

impl Site for Arc<Niches> {
    fn info(&self) -> &Info {
        &self.info
    }

    fn shorts(&self, source: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        self.asked.lock().unwrap().push(source.clone());
        Box::pin(async move {
            let name = match source {
                ShortsSource::Everything => "all".to_owned(),
                ShortsSource::Niche(id) if id == "gone" => return Err(Error::NotFound.into()),
                ShortsSource::Niche(id) | ShortsSource::Creator(id) => id,
            };
            let page: u32 = cursor.map_or(0, |cursor| cursor.parse().unwrap());
            let short = |number| Short {
                item: item(&format!("{name} {number}")),
                url: "address".into(),
                media: Some(media("from the list")),
                niches: vec![niche("niches", "one").item],
                liked: None,
                view_ticket: None,
            };
            let items = (page * 6..page * 6 + 6).map(short).collect();
            Ok(ShortPage { items, next: Some((page + 1).to_string()) })
        })
    }
}

fn with_niches(follows: &[&str]) -> (Arc<Niches>, Core) {
    let features = Features::SHORTS | Features::NICHES | Features::CREATOR_SHORTS;
    let info = Info { features, ..site("niches", true).info.clone() };
    let site = Arc::new(Niches { info, asked: Mutex::default() });
    let core = Core::with_sites(vec![Arc::new(site.clone())], Library::in_memory().unwrap());
    for id in follows {
        core.library().follow_niche(&niche("niches", id)).unwrap();
    }
    (site, core)
}

/// The IDs on a page, and its cursor.
async fn page(core: &Core, cursor: Option<String>) -> (Vec<String>, Option<String>) {
    let page = core.shorts_page("niches", cursor).await.unwrap();
    (page.items.into_iter().map(|item| item.id).collect(), page.next)
}

#[tokio::test]
async fn most_are_of_what_someone_follows() {
    let (_, core) = with_niches(&["one", "two"]);
    let who = CreatorItem { id: "who".into(), name: "Who".into(), avatar: None, ai: false };
    core.library().subscribe(&SiteCreator { site: "niches".into(), item: who }).unwrap();
    let (ids, next) = page(&core, None).await;
    let of = |name: &str| ids.iter().filter(|id| id.starts_with(name)).count();
    assert_eq!([of("one"), of("two"), of("who"), of("all")], [6; 4]);
    for four in ids.chunks(4) {
        assert!(four[3].starts_with("all"), "{four:?}");
    }
    let (second, _) = page(&core, next).await;
    assert!(second.iter().all(|id| !ids.contains(id)));
}

#[tokio::test]
async fn what_someone_follows_takes_turns() {
    let names = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let (site, core) = with_niches(&names);
    let (_, next) = page(&core, None).await;
    assert_eq!(site.asked.lock().unwrap().len(), 5, "not all at once");
    page(&core, next).await;
    let mut asked: Vec<_> = site.asked.lock().unwrap().iter().filter_map(niche_of).collect();
    asked.sort();
    assert_eq!(asked, names, "each once");
}

fn niche_of(source: &ShortsSource) -> Option<String> {
    if let ShortsSource::Niche(id) = source { Some(id.clone()) } else { None }
}

#[tokio::test]
async fn niches_get_turns_beside_thousands_of_creators() {
    let (site, core) = with_niches(&["one", "two"]);
    for number in 0..2_000 {
        let id = format!("creator {number}");
        let item = CreatorItem { name: id.clone(), id, avatar: None, ai: false };
        core.library().subscribe(&SiteCreator { site: "niches".into(), item }).unwrap();
    }
    let mut cursor = None;
    for _ in 0..3 {
        cursor = page(&core, cursor).await.1;
        let asked = std::mem::take(&mut *site.asked.lock().unwrap());
        assert_eq!(asked.iter().filter_map(niche_of).count(), 2, "{asked:?}");
        assert_eq!(asked.len(), 5);
    }
    assert!(cursor.unwrap().len() < 10_000, "not all of them are in the cursor");
}

#[tokio::test]
async fn goes_on_without_a_niche_that_is_gone_and_without_what_was_watched() {
    let (site, core) = with_niches(&["gone", "one"]);
    let watched = SiteVideo { site: "niches".into(), item: item("one 0") };
    core.library().watched_short(&watched, None).unwrap();
    let (ids, next) = page(&core, None).await;
    assert!(ids.contains(&"one 1".into()) && !ids.contains(&"one 0".into()));
    page(&core, next).await;
    let asked = site.asked.lock().unwrap();
    let gone = asked.iter().filter(|source| niche_of(source).as_deref() == Some("gone"));
    assert_eq!(gone.count(), 1);
}

#[tokio::test]
async fn a_short_says_which_niches_it_is_in() {
    let (_, core) = with_niches(&[]);
    let what = What::Niche { site: "niches".into(), id: "two".into(), name: "Two".into() };
    let mut feed = core.feed(what);
    let request = feed.more().remove(0);
    let page = core.page(feed.what(), request).await;
    feed.loaded("niches", page.map_err(Arc::new), true);
    assert_eq!(feed.videos()[0].item.id, "two 0");
    let video = core.short(&feed.videos()[0]).await.unwrap();
    assert_eq!(video.niches[0].id, "one");
}
