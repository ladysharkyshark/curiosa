use std::time::Duration;

use super::*;
use crate::testing::item;
use crate::types::{CreatorItem, Error, Info};
use crate::{Library, Site};

/// Words that every video can have, so that some don't matter.
const OTHER: [&str; 6] = ["Morning", "Evening", "Long", "Quiet", "Sunny", "Rainy"];

fn candidate(id: &str, title: &str, creator: &str) -> Candidate {
    let creator = CreatorItem { id: creator.into(), name: creator.into(), avatar: None, ai: false };
    let item = VideoItem { title: title.into(), creator: Some(creator), ..item(id) };
    Candidate {
        video: Arc::new(SiteVideo { site: "a".into(), item }),
        key: None,
        related: vec![],
        everyone: true,
        known: false,
        shown: 0,
    }
}

fn signal(key: i64, title: &str, tags: &[&str], weight: f64) -> Signal {
    Signal {
        key: Some(key),
        site: "a".into(),
        id: format!("signal {key}"),
        title: title.into(),
        tags: tags.iter().map(|tag| (*tag).into()).collect(),
        creators: vec![],
        weight,
    }
}

/// Videos about four things, 25 of each, which have their number behind it.
fn many() -> Vec<Candidate> {
    let things = ["garden", "kitchen", "mountain", "harbour"];
    let of = |thing: &str| {
        let title = |index: usize| format!("{} in the {thing}", OTHER[index % OTHER.len()]);
        let video = |index| {
            candidate(&format!("{thing} {index}"), &title(index), &format!("{thing} {index}"))
        };
        // Not the same title and length twice.
        (0..25).map(video).map(with_length).collect::<Vec<_>>()
    };
    things.into_iter().flat_map(of).collect()
}

fn with_length(mut candidate: Candidate) -> Candidate {
    let video = Arc::make_mut(&mut candidate.video);
    video.item.duration = video.item.id.rsplit(' ').next().unwrap().parse().ok();
    candidate
}

/// Five videos that someone likes, about these things.
fn likes(things: [&str; 5]) -> Vec<Signal> {
    let signal = |(key, thing): (usize, &str)| signal(key as i64, "Some title", &[thing], 1.0);
    things.into_iter().enumerate().map(signal).collect()
}

fn ids(list: &Recommendations) -> Vec<&str> {
    list.videos.iter().map(|entry| entry.video.item.id.as_str()).collect()
}

/// How many of the first ones are about it, without the surprises.
fn count(list: &Recommendations, thing: &str) -> usize {
    let first = list.videos.iter().take(20).filter(|entry| entry.reason != Reason::Everyone);
    first.filter(|entry| entry.video.item.title.contains(thing)).count()
}

#[test]
fn finds_what_has_the_tags_of_liked_videos() {
    let list = recommend(&likes(["Garden"; 5]), many(), 1);
    assert!(!list.few);
    assert_eq!(count(&list, "garden"), 16);
    assert_eq!(list.videos[0].reason, Reason::Words("garden".into()));
    // One of five is something else.
    let surprises = list.videos[..20].iter().filter(|entry| entry.reason == Reason::Everyone);
    assert_eq!(surprises.count(), 4);
    assert_eq!(list.videos[4].reason, Reason::Everyone);
}

#[test]
fn a_smaller_taste_gets_its_share() {
    let list = recommend(&likes(["garden", "garden", "garden", "garden", "harbour"]), many(), 1);
    let (garden, harbour) = (count(&list, "garden"), count(&list, "harbour"));
    assert!((2..=8).contains(&harbour) && garden > harbour, "{garden} and {harbour}");
}

#[test]
fn leaves_out_what_someone_does_not_want() {
    let mut signals = likes(["garden", "garden", "garden", "kitchen", "kitchen"]);
    let mut counts = vec![];
    for key in 5..9 {
        counts.push(count(&recommend(&signals, many(), 1), "kitchen"));
        signals.push(signal(key, "Another", &["kitchen"], -1.5));
    }
    // Each time a bit less, because the first one can have been about something else.
    assert!(counts.is_sorted_by(|a, b| a > b) && counts[3] < counts[0] / 2, "{counts:?}");
}

#[test]
fn knows_nobody_at_first() {
    let list = recommend(&likes(["garden"; 5])[..4], many(), 1);
    assert!(list.few);
    assert_eq!(list.videos.len(), 100);
    assert!(list.videos.iter().all(|entry| entry.reason == Reason::Everyone));
    assert_eq!(ids(&list), ids(&recommend(&[], many(), 1)));
    assert_ne!(ids(&list), ids(&recommend(&[], many(), 2)), "another list every time");
    assert!(recommend(&likes(["garden"; 5]), vec![], 1).videos.is_empty());
}

#[test]
fn trusts_what_the_site_shows_beside_a_video() {
    let mut candidates = many();
    let mut other = candidate("other", "Nothing of that", "somebody");
    (other.related, other.everyone) = (vec![3], false);
    candidates.push(other);
    let mut signals = likes(["garden"; 5]);
    signals[3].title = "A good one".into();
    let list = recommend(&signals, candidates, 1);
    let other = list.videos[..5].iter().find(|entry| entry.video.item.id == "other").unwrap();
    assert_eq!(other.reason, Reason::Related("A good one".into()));
}

#[test]
fn finds_creators_by_their_name() {
    let mut candidates = many();
    candidates.push(candidate("theirs", "Nothing of that", "Zoë Example"));
    let mut signals = likes(["garden"; 5]);
    signals[0].creators = vec!["zoe example".into()];
    let list = recommend(&signals, candidates, 1);
    let theirs = list.videos.iter().find(|entry| entry.video.item.id == "theirs").unwrap();
    assert_eq!(theirs.reason, Reason::Creator("Zoë Example".into()));
}

#[test]
fn what_was_watched_or_ignored_comes_later() {
    let place = |change: fn(&mut Candidate)| {
        let mut candidates = many();
        change(&mut candidates[0]);
        let list = recommend(&likes(["garden"; 5]), candidates, 1);
        list.videos.iter().position(|entry| entry.video.item.id == "garden 0").unwrap()
    };
    let usual = place(|_| {});
    assert!(place(|candidate| candidate.known = true) > usual + 5);
    assert!(place(|candidate| candidate.shown = 3) > usual + 5);
    assert_eq!(place(|candidate| candidate.shown = 2), usual);
}

#[test]
fn not_only_one_creator_and_nothing_twice() {
    let mut candidates = many();
    for candidate in &mut candidates[..10] {
        let video = Arc::make_mut(&mut candidate.video);
        video.item.creator.as_mut().unwrap().id = "same".into();
    }
    // The same video on another site.
    let mut twin = candidates[20].clone();
    Arc::make_mut(&mut twin.video).site = "b".into();
    candidates.push(twin);
    let list = recommend(&likes(["garden"; 5]), candidates, 1);
    let same = |entry: &Recommendation| entry.video.item.creator.as_ref().unwrap().id == "same";
    for some in list.videos.windows(WINDOW).take(50) {
        assert!(some.iter().filter(|entry| same(entry)).count() <= SAME_CREATOR);
    }
    // But they are not left out.
    assert_eq!(list.videos.len(), 100);
}

#[test]
fn measures_how_well_it_works() {
    let candidates = many();
    // Their titles say what they are about, as those of the candidates.
    let titled =
        |key, thing: &str| signal(key, &format!("Something in the {thing}"), &[thing], 1.0);
    let fits: Vec<_> = (0..8).map(|key| titled(key, "garden")).collect();
    let good = measure(&fits, &candidates).unwrap();
    assert_eq!((good.videos, good.with_tags, good.others), (8, 8, 100));
    assert!(good.median < 0.1 && good.in_first_tenth > 0.9, "{good:?}");
    // Nothing leads from one of these to another.
    let things = ["one", "two", "three", "four", "five", "six"];
    let random: Vec<_> =
        (0..).zip(things).map(|(key, thing)| signal(key, thing, &[], 1.0)).collect();
    assert_eq!(measure(&random, &candidates).unwrap().median, 0.5);
    assert_eq!(measure(&fits[..1], &candidates), None);
}

/// The list has to be there before someone wonders where it is.
#[test]
fn is_fast_enough() {
    let word = |number: usize| format!("word{}", number * number % 997);
    let title = |index: usize| (0..8).map(|part| word(index * 7 + part * 31)).collect::<Vec<_>>();
    let candidates: Vec<_> = (0..3000)
        .map(|index| candidate(&index.to_string(), &title(index).join(" "), &word(index)))
        .collect();
    let signals: Vec<_> = (0..200)
        .map(|index| {
            let tags = title(index * 3 + 1);
            let tags: Vec<_> = tags.iter().map(String::as_str).collect();
            signal(index as i64, &title(index * 5).join(" "), &tags, 1.0)
        })
        .collect();
    let start = std::time::Instant::now();
    assert_eq!(recommend(&signals, candidates, 1).videos.len(), LENGTH);
    // Without optimisation, and beside other tests.
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

struct Fake(Info, std::sync::Mutex<Result<Vec<VideoItem>, Error>>, std::sync::atomic::AtomicU32);

impl Site for Fake {
    fn info(&self) -> &Info {
        &self.0
    }

    fn home(&self, _: HomeSection, _: Option<String>) -> Answer<'_, crate::types::VideoPage> {
        self.2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let items = self.1.lock().unwrap().clone();
        Box::pin(async { Ok(crate::types::VideoPage { items: items?, next: None }) })
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, crate::types::RequestError> {
        let picture = if url == "old" {
            Err(crate::types::RequestError::Status(403))
        } else {
            Ok(b"picture".into())
        };
        Box::pin(async { picture })
    }
}

fn core() -> (Core, Arc<Fake>) {
    let info = Info {
        id: "a".into(),
        name: "A".into(),
        version: 1,
        site_hosts: vec![],
        media_hosts: vec![],
        login_values: vec![],
        token_page: None,
        settings: vec![],
        features: crate::types::Features::POPULAR,
        sorts: vec![],
        filters: vec![],
    };
    let items = many().into_iter().map(|candidate| candidate.video.item.clone()).collect();
    let site = Arc::new(Fake(info, std::sync::Mutex::new(Ok(items)), Default::default()));
    (Core::with_sites(vec![site.clone()], Library::in_memory().unwrap()), site)
}

fn asked(site: &Fake) -> u32 {
    site.2.swap(0, std::sync::atomic::Ordering::Relaxed)
}

fn page(tags: &[&str], related: Vec<VideoItem>) -> Video {
    Video {
        item: item("1"),
        url: String::new(),
        description: None,
        favourite: None,
        performers: vec![],
        tags: tags.iter().map(|tag| (*tag).into()).collect(),
        related,
        media: Err(Error::PremiumRequired),
    }
}

fn watch(core: &Core, id: &str, video: &Video) {
    let library = core.library();
    let site_video = SiteVideo { site: "a".into(), item: VideoItem { id: id.into(), ..item(id) } };
    library.open_video(&site_video).unwrap();
    core.learn("a", id, video);
    for step in 1..=60 {
        let position = Duration::from_secs(step * 5);
        library.watched_to("a", id, position, Some(Duration::from_secs(600))).unwrap();
    }
}

#[tokio::test]
async fn learns_from_watching_and_forgets_it_again() {
    let (core, site) = core();
    let first = core.recommend().await.unwrap();
    assert!(first.list.few && first.failed.is_empty());
    assert_eq!((first.list.videos.len(), asked(&site)), (100, 1));
    // The same for a day, without asking.
    let again = core.recommend().await.unwrap();
    assert_eq!((ids(&again.list), asked(&site)), (ids(&first.list), 0));

    for id in ["1", "2", "3", "4", "5"] {
        watch(&core, id, &page(&["harbour"], vec![]));
    }
    core.ask_again(&What::Recommended);
    let list = core.recommend().await.unwrap().list;
    assert_eq!((list.few, asked(&site)), (false, 0));
    assert_eq!(list.videos[0].reason, Reason::Words("harbour".into()));
    core.library().clear_history().unwrap();
    assert!(core.recommend().await.unwrap().list.few);

    // The next day, it asks for what is new.
    core.library().wait(Duration::from_secs(25 * 60 * 60));
    core.recommend().await.unwrap();
    assert_eq!(asked(&site), 1);
}

#[tokio::test]
async fn learns_nothing_if_someone_does_not_want_that() {
    let (core, _) = core();
    core.recommend().await.unwrap();
    let video = page(&["harbour"], vec![item("related")]);
    core.library().change_settings(|settings| settings.history_paused = true).unwrap();
    // This one is in the library, but not because someone watched it.
    let later = SiteVideo { site: "a".into(), item: item("later") };
    core.library().add_to_playlist(crate::PlaylistId::WATCH_LATER, &later).unwrap();
    watch(&core, "later", &video);
    core.library().change_settings(|settings| settings.history_paused = false).unwrap();
    core.library().set_incognito(true).unwrap();
    watch(&core, "later", &video);
    core.library().set_incognito(false).unwrap();
    assert!(core.library().signals().unwrap().is_empty());
    assert!(core.library().candidates(&["a".into()]).unwrap().iter().all(|video| video.everyone));
}

#[tokio::test]
async fn not_interested_can_be_undone() {
    let (core, _) = core();
    let video = core.recommend().await.unwrap().list.videos[0].video.clone();
    let has = |list: &Recommendations| list.videos.iter().any(|entry| entry.video == video);
    core.library().not_interested(&video, true).unwrap();
    assert!(!has(&core.recommend().await.unwrap().list));
    core.library().not_interested(&video, false).unwrap();
    assert!(has(&core.recommend().await.unwrap().list));

    core.library().not_interested(&video, true).unwrap();
    core.ask_again(&What::Recommended);
    assert!(!has(&core.recommend().await.unwrap().list));
    assert_eq!(core.library().not_interested_count().unwrap(), 1);
    core.library().clear_not_interested().unwrap();
    assert!(has(&core.recommend().await.unwrap().list));
}

#[tokio::test]
async fn says_which_sites_failed_and_tries_again() {
    let (core, site) = core();
    let items = std::mem::replace(&mut *site.1.lock().unwrap(), Err(Error::NotFound));
    let nothing = core.recommend().await.unwrap();
    assert!(nothing.list.videos.is_empty() && nothing.failed[0].0 == "a");
    *site.1.lock().unwrap() = items;
    assert_eq!(core.recommend().await.unwrap().list.videos.len(), 100);
}

#[tokio::test]
async fn leaves_out_sites_that_are_turned_off() {
    let (core, _) = core();
    assert!(!core.recommend().await.unwrap().list.videos.is_empty());
    core.library().change_settings(|settings| settings.sites_off = vec!["a".into()]).unwrap();
    assert!(core.recommend().await.unwrap().list.videos.is_empty());
}

#[tokio::test]
async fn keeps_pictures_because_their_addresses_expire() {
    let (core, site) = core();
    for item in site.1.lock().unwrap().as_mut().unwrap() {
        item.thumbnail = Some("old".into());
    }
    let list = core.recommend().await.unwrap().list;
    let (first, second) = (list.videos[0].video.clone(), list.videos[1].video.clone());
    let mut loads = (*first).clone();
    loads.item.thumbnail = Some("new".into());
    assert_eq!(core.thumbnail(&loads).await.unwrap(), b"picture");
    assert_eq!(core.thumbnail(&first).await.unwrap(), b"picture");
    // On the same day, something else is wrong.
    core.thumbnail(&second).await.unwrap_err();
    let count = || core.library().candidates(&["a".into()]).unwrap().len();
    assert_eq!(count(), 100);
    core.library().wait(Duration::from_secs(25 * 60 * 60));
    core.thumbnail(&second).await.unwrap_err();
    assert_eq!(count(), 99);
}
