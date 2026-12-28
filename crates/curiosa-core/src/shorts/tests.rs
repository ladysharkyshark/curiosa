use std::sync::Mutex;

use super::*;
use crate::testing::item;
use crate::types::{Error, Features, Info, Protocol, Quality, Short, Stream, VideoItem};
use crate::{Library, Site};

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
    Media { streams: vec![stream], subtitles: vec![] }
}

impl Site for Arc<Fake> {
    fn info(&self) -> &Info {
        &self.info
    }

    fn shorts(&self, cursor: Option<String>) -> Answer<'_, ShortPage> {
        Box::pin(async move {
            let page: u32 = cursor.map_or(0, |cursor| cursor.parse().unwrap());
            let short = |number: u32| Short {
                item: item(&format!("{}{number}", self.info.id)),
                url: "address".into(),
                media: self.quick.then(|| media("from the list")),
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
                favourite: None,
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
