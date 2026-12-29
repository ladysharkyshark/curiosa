use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use broadcast_core::ids::TrackId;
use tempfile::TempDir;
use transmux::DemuxEvent;

use super::*;
use crate::download::job::TRIES_FOR_SAME;
use crate::testing::item;
use crate::types::*;
use crate::{Answer, Library, Response, Site};

macro_rules! data {
    ($($name:literal)*) => { &[$(($name, include_bytes!(concat!("testdata/", $name)))),*] };
}
const DATA: &[(&str, &[u8])] = data!(
    "file.mp4" "ts0.ts" "ts1.ts" "ts2.ts" "av1-init.mp4" "av1-0.m4s" "av1-1.m4s" "av1-2.m4s"
    "sound-init.mp4" "sound-0.m4s" "sound-1.m4s" "sound-2.m4s" "sound-3.m4s"
);
const FILE: &[u8] = include_bytes!("testdata/file.mp4");

/// Only the start of one, because we don't look further.
const MATROSKA: &[u8] = b"\x1a\x45\xdf\xa3\x8b\x42\x82\x88matroska";

const TS: &str = "#EXTM3U\n#EXTINF:1,\nts0.ts\n#EXTINF:1,\nts1.ts\n#EXTINF:1,\nts2.ts\n";
const AV1: &str = "#EXTM3U\n#EXT-X-MAP:URI=\"av1-init.mp4\"\n#EXTINF:1,\nav1-0.m4s\n\
                   #EXTINF:1,\nav1-1.m4s\n#EXTINF:1,\nav1-2.m4s\n";
const SOUND: &str = "#EXTM3U\n#EXT-X-MAP:URI=\"sound-init.mp4\"\n#EXTINF:1,\nsound-0.m4s\n\
                     #EXTINF:1,\nsound-1.m4s\n#EXTINF:1,\nsound-2.m4s\n#EXTINF:0.02,\nsound-3.m4s\n";
const MAIN: &str = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",NAME=\"s\",URI=\"sound.m3u8\"\n\
                    #EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=256x144,CODECS=\"avc1.1\"\nts.m3u8\n\
                    #EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=1920x1080,CODECS=\"av01.1\",AUDIO=\"s\"\n\
                    av1.m3u8\n";

/// A site whose addresses only work for a while, and whose connections can break off.
struct Fake {
    info: Info,
    streams: Vec<Stream>,
    /// Counts up with each call, and is part of all addresses.
    link: AtomicUsize,
    /// How many requests an address survives.
    uses: usize,
    used: AtomicUsize,
    /// Breaks off after this many bytes.
    most: usize,
    ranges: bool,
    requests: AtomicU32,
    /// What the next calls for the video fail with.
    down: Mutex<Vec<RequestError>>,
    /// The playlists that the calls lead to, if not always the same. An empty one stands for no
    /// streams at all.
    kinds: Vec<&'static str>,
}

impl Fake {
    fn new(streams: Vec<Stream>) -> Self {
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
            features: Features::empty(),
            sorts: vec![],
            filters: vec![],
        };
        Self {
            info,
            streams,
            link: AtomicUsize::new(0),
            uses: usize::MAX,
            used: AtomicUsize::new(0),
            most: usize::MAX,
            ranges: true,
            requests: AtomicU32::new(0),
            down: Mutex::default(),
            kinds: vec![],
        }
    }
}

fn stream(name: &str, protocol: Protocol, quality: Quality) -> Stream {
    let headers = vec![Header { name: "Referer".into(), value: "https://fake.test/".into() }];
    Stream { url: name.into(), protocol, quality, codec: None, headers }
}

impl Site for Fake {
    fn info(&self) -> &Info {
        &self.info
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(async move {
            if id == "gone" {
                return Err(Error::NotFound.into());
            }
            if let Some(error) = self.down.lock().unwrap().pop() {
                return Err(Error::Request(error).into());
            }
            let link = self.link.fetch_add(1, Relaxed) + 1;
            self.used.store(0, Relaxed);
            let mut streams = self.streams.clone();
            if !self.kinds.is_empty() && self.kinds[(link - 1) % self.kinds.len()].is_empty() {
                streams.clear();
            }
            for stream in &mut streams {
                if !self.kinds.is_empty() {
                    stream.url = self.kinds[(link - 1) % self.kinds.len()].into();
                }
                stream.url = format!("https://cdn.fake.test/{link}/{}", stream.url);
            }
            let performer = |name: &str| CreatorItem {
                id: name.into(),
                name: name.into(),
                avatar: None,
                ai: false,
            };
            Ok(Video {
                item: item(&id),
                url: format!("https://fake.test/{id}"),
                description: None,
                liked: None,
                view_ticket: None,
                niches: vec![],
                performers: vec![performer("Ann"), performer("Bo")],
                tags: vec!["one".into(), "two".into()],
                related: vec![],
                media: Ok(Media { streams, subtitles: vec![], intro: None }),
            })
        })
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [Header],
    ) -> Answer<'a, (String, Response), RequestError> {
        Box::pin(async move {
            // The parts arrive one after another.
            let part = url.chars().filter_map(|c| c.to_digit(10)).next_back().unwrap_or(0);
            tokio::time::sleep(Duration::from_secs(1 + u64::from(part))).await;
            self.requests.fetch_add(1, Relaxed);
            let header = |name: &str| headers.iter().find(|header| header.name == name);
            assert_eq!(header("Referer").unwrap().value, "https://fake.test/");
            let (link, name) =
                url.strip_prefix("https://cdn.fake.test/").unwrap().split_once('/').unwrap();
            let status = |status| Ok((url.to_owned(), Response { status, ..Response::default() }));
            let old = link != self.link.load(Relaxed).to_string();
            if self.uses < usize::MAX && (old || self.used.fetch_add(1, Relaxed) >= self.uses) {
                return status(410);
            }
            if name == "elsewhere.mp4" {
                let url = "https://1-2-3-4.other.test/secret/path".into();
                return Err(RequestError::NotAllowed(url));
            }
            let all: &[u8] = match name {
                "ts.m3u8" => TS.as_bytes(),
                "av1.m3u8" => AV1.as_bytes(),
                "sound.m3u8" => SOUND.as_bytes(),
                "main.m3u8" => MAIN.as_bytes(),
                "file.mkv" => MATROSKA,
                "page.mp4" => b"<html>This video cannot be shown</html>",
                name => match DATA.iter().find(|(other, _)| *other == name) {
                    Some((_, data)) => data,
                    None => return status(404),
                },
            };
            let range = header("range").filter(|_| self.ranges);
            let start: usize = range.map_or(0, |range| {
                range
                    .value
                    .strip_prefix("bytes=")
                    .unwrap()
                    .split('-')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap()
            });
            let data = &all[start..];
            let named = |name: &str, value: String| Header { name: name.into(), value };
            let mut headers = vec![named("Content-Length", data.len().to_string())];
            if range.is_some() {
                let range = format!("bytes {start}-{}/{}", all.len() - 1, all.len());
                headers.push(named("Content-Range", range));
            }
            let body = data[..data.len().min(self.most)].to_vec().into();
            let status = if range.is_some() { 206 } else { 200 };
            Ok((url.to_owned(), Response { status, headers, body, ..Response::default() }))
        })
    }
}

struct Test {
    core: Core,
    site: Arc<Fake>,
    folder: TempDir,
}

impl Test {
    fn new(site: Fake) -> Self {
        let site = Arc::new(site);
        let core = Core::with_sites(vec![site.clone()], Library::in_memory().unwrap());
        Self { core, site, folder: tempfile::tempdir().unwrap() }
    }

    fn add(&self, id: &str) -> DownloadId {
        let video = SiteVideo { site: "fake".into(), item: item(id) };
        self.core.download(&video, self.folder.path()).unwrap()
    }

    fn get(&self, id: DownloadId) -> Download {
        let downloads = self.core.downloads().unwrap();
        downloads.into_iter().find(|download| download.id == id).unwrap()
    }

    /// Runs the queue until something is true.
    async fn until(&self, done: impl Fn(&Self) -> bool) {
        let mut changes = self.core.download_changes();
        let wait = async {
            while !done(self) {
                changes.next().await;
            }
        };
        tokio::select! {
            () = self.core.run_downloads() => {}
            result = tokio::time::timeout(Duration::from_secs(3600), wait) => result.unwrap(),
        }
    }

    async fn until_done(&self, id: DownloadId) -> Download {
        self.until(|test| match test.get(id).state {
            DownloadState::Failed(error) => panic!("{error}"),
            state => state == DownloadState::Done,
        })
        .await;
        self.get(id)
    }

    fn files(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.folder.path()).unwrap();
        files.map(|file| file.unwrap().file_name().into_string().unwrap()).collect()
    }
}

/// How many pictures and pieces of sound a file has, and the seconds of the pictures.
fn contents(file: &Path) -> (usize, usize, f64) {
    let mut tracks = HashMap::new();
    let mut counts: HashMap<TrackId, (usize, f64)> = HashMap::new();
    let stop = std::sync::atomic::AtomicBool::new(false);
    join::read(&join::Inputs { files: &[file.into()], stop: &stop }, &mut |event| {
        match event {
            DemuxEvent::TrackAdded(track) => {
                tracks.insert(track.track_id, track);
            }
            DemuxEvent::Sample { track_id, sample, .. } => {
                let count = counts.entry(track_id).or_default();
                count.0 += 1;
                count.1 += f64::from(sample.timing.unwrap().duration().unwrap());
            }
            _ => {}
        }
        Ok(())
    })
    .unwrap();
    let mut result = (0, 0, 0.0);
    for (id, track) in tracks {
        let (count, duration) = counts[&id];
        if track.config.is_video() {
            (result.0, result.2) = (count, duration / f64::from(track.timescale.get()));
        } else {
            result.1 = count;
        }
    }
    result
}

const HEIGHT: Quality = Quality::Height(720);

#[tokio::test(start_paused = true)]
async fn downloads_a_file() {
    let test = Test::new(Fake::new(vec![stream("file.mp4", Protocol::File, HEIGHT)]));
    let id = test.add("a/1");
    let done = test.until_done(id).await;
    assert_eq!(test.files(), ["Video a 1 [a 1].mp4"]);
    assert_eq!(done.file, test.folder.path().join("Video a 1 [a 1].mp4"));
    assert_eq!((done.height, done.size), (Some(720), Some(done.file.metadata().unwrap().len())));
    let before = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(before.path(), FILE).unwrap();
    assert_eq!(contents(&done.file), contents(before.path()));

    let tag = mp4ameta::Tag::read_from_path(&done.file).unwrap();
    assert_eq!(tag.title(), Some("Video a/1"));
    assert_eq!(tag.artist(), Some("Ann, Bo"));
    assert_eq!(tag.genre(), Some("one, two"));
    assert_eq!(tag.comment(), Some("https://fake.test/a/1"));

    assert_eq!(test.core.library().downloaded(&done.video).unwrap(), Some(done.file.clone()));
    // Nothing happens, because it is there.
    assert_eq!(test.add("a/1"), id);
    assert_eq!(test.get(id).state, DownloadState::Done);
    test.core.remove_download(id, false).unwrap();
    assert!(done.file.exists());
    assert_eq!(test.core.downloads().unwrap(), []);
    // The old file has the name now.
    let id = test.add("a/1");
    let done = test.until_done(id).await;
    assert!(done.file.ends_with("Video a 1 [a 1] (2).mp4"));
    test.core.remove_download(id, true).unwrap();
    assert!(!done.file.exists());
}

#[tokio::test(start_paused = true)]
async fn keeps_other_kinds_of_files_as_they_are() {
    let test = Test::new(Fake::new(vec![stream("file.mkv", Protocol::File, Quality::Height(0))]));
    let done = test.until_done(test.add("1")).await;
    assert_eq!(test.files(), ["Video 1 [1].mkv"]);
    assert_eq!(std::fs::read(&done.file).unwrap(), MATROSKA);
    // The site doesn't know the height.
    assert_eq!(done.height, None);
    assert_eq!(test.core.library().downloaded(&done.video).unwrap(), Some(done.file));
}

#[tokio::test(start_paused = true)]
async fn carries_on_when_the_connection_breaks_off() {
    let streams = vec![stream("file.mp4", Protocol::File, HEIGHT)];
    let test = Test::new(Fake { most: 3000, ..Fake::new(streams) });
    let done = test.until_done(test.add("1")).await;
    assert_eq!(contents(&done.file).0, 30);
    // Each request gets the next piece.
    assert_eq!(test.site.requests.load(Relaxed) as usize, FILE.len().div_ceil(3000));
}

#[tokio::test(start_paused = true)]
async fn starts_a_file_again_without_ranges() {
    let streams = vec![stream("file.mp4", Protocol::File, HEIGHT)];
    let test = Test::new(Fake { most: 3000, ranges: false, ..Fake::new(streams.clone()) });
    let id = test.add("1");
    test.until(|test| matches!(test.get(id).state, DownloadState::Failed(_))).await;
    assert_eq!(test.files(), [".Video 1 [1].part"]);

    // Another run of the app, and the server works again.
    let site = Arc::new(Fake { ranges: false, ..Fake::new(streams) });
    let core = Core::with_sites(vec![site.clone()], test.core.library().clone());
    let test = Test { core, site, folder: test.folder };
    test.core.resume_download(id).unwrap();
    let done = test.until_done(id).await;
    assert_eq!(contents(&done.file).0, 30);
}

#[tokio::test(start_paused = true)]
async fn joins_hls_and_renews_its_links() {
    let streams = vec![stream("ts.m3u8", Protocol::Hls, HEIGHT)];
    // Each address only lasts for the playlist and one part.
    let test = Test::new(Fake { uses: 2, ..Fake::new(streams) });
    let done = test.until_done(test.add("1")).await;
    let (pictures, sounds, seconds) = contents(&done.file);
    assert_eq!((pictures, seconds.round()), (30, 3.0));
    assert!(sounds > 125, "{sounds}");
    assert_eq!(test.files().len(), 1);
    assert_eq!(test.site.link.load(Relaxed), 3);
}

#[tokio::test(start_paused = true)]
async fn finds_the_best_quality_in_a_playlist() {
    let streams = vec![
        stream("file.mp4", Protocol::File, HEIGHT),
        stream("main.m3u8", Protocol::Hls, Quality::Adaptive),
    ];
    let test = Test::new(Fake::new(streams.clone()));
    let done = test.until_done(test.add("1")).await;
    // It has separate sound.
    assert_eq!(done.height, Some(1080));
    let (pictures, sounds, seconds) = contents(&done.file);
    assert_eq!((pictures, seconds.round()), (30, 3.0));
    assert!(sounds > 125, "{sounds}");

    for (max, height) in [(1000, 720), (500, 144), (100, 144)] {
        let test = Test::new(Fake::new(streams.clone()));
        test.core.library().change_settings(|s| s.download_height = Some(max)).unwrap();
        assert_eq!(test.until_done(test.add("1")).await.height, Some(height));
    }
}

#[tokio::test(start_paused = true)]
async fn takes_another_one_if_the_best_is_broken() {
    let streams = vec![
        stream("missing.mp4", Protocol::File, Quality::Height(1080)),
        stream("page.mp4", Protocol::File, HEIGHT),
        stream("file.mp4", Protocol::File, Quality::Height(480)),
    ];
    let test = Test::new(Fake::new(streams));
    assert_eq!(test.until_done(test.add("1")).await.height, Some(480));
}

#[tokio::test(start_paused = true)]
async fn refuses_other_hosts() {
    let elsewhere = stream("elsewhere.mp4", Protocol::File, Quality::Height(1080));
    let streams = vec![elsewhere.clone(), stream("file.mp4", Protocol::File, HEIGHT)];
    let test = Test::new(Fake::new(streams));
    assert_eq!(test.until_done(test.add("1")).await.height, Some(720));

    let test = Test::new(Fake::new(vec![elsewhere]));
    let id = test.add("1");
    test.until(|test| matches!(test.get(id).state, DownloadState::Failed(_))).await;
    let DownloadState::Failed(error) = test.get(id).state else { unreachable!() };
    assert!(
        error.contains("other.test") && !error.contains("secret") && !error.contains("1-2"),
        "{error}"
    );
    assert_eq!(test.files(), Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn pauses_and_removes() {
    let streams = vec![stream("ts.m3u8", Protocol::Hls, HEIGHT)];
    let test = Test::new(Fake::new(streams));
    let (one, two) = (test.add("1"), test.add("2"));
    let started = |test: &Test, id| match test.get(id).state {
        DownloadState::Running { received, progress, .. } => {
            received > 0 && progress.is_some_and(|progress| progress > 0.0)
        }
        _ => false,
    };
    let paused = std::cell::Cell::new(false);
    test.until(|test| {
        if !paused.get() && started(test, one) && started(test, two) {
            test.core.pause_download(one).unwrap();
            paused.set(true);
        }
        test.get(two).state == DownloadState::Done
    })
    .await;
    assert_eq!(test.get(one).state, DownloadState::Paused);
    assert!(test.files().contains(&".Video 1 [1].part".into()));
    test.core.remove_download(one, false).unwrap();
    assert_eq!(test.files(), ["Video 2 [2].mp4"]);
}

#[tokio::test(start_paused = true)]
async fn waits_for_its_turn() {
    let test = Test::new(Fake::new(vec![stream("file.mp4", Protocol::File, HEIGHT)]));
    test.core.library().change_settings(|settings| settings.downloads_at_once = 1).unwrap();
    let (one, two) = (test.add("1"), test.add("2"));
    test.until(|test| {
        let (one, two) = (test.get(one).state, test.get(two).state);
        assert!(one == DownloadState::Done || two == DownloadState::Waiting, "{one:?}, {two:?}");
        two == DownloadState::Done
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_why_it_failed() {
    let test = Test::new(Fake::new(vec![]));
    let id = test.add("gone");
    test.until(|test| matches!(test.get(id).state, DownloadState::Failed(_))).await;
    let error = "Fake doesn't have this. It may be deleted or private.";
    assert_eq!(test.get(id).state, DownloadState::Failed(error.into()));
    test.core.library().set_incognito(true).unwrap();
    let video = SiteVideo { site: "fake".into(), item: item("1") };
    let result = test.core.download(&video, test.folder.path());
    assert!(matches!(result, Err(LibraryError::Incognito)));
    test.core.remove_download(id, false).unwrap();
    assert_eq!(test.files(), Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn waits_for_the_connection() {
    let offline = RequestError::Network(format!("{}: x", crate::http::OFFLINE));
    // Many more than it tries when a server fails.
    for error in [offline, RequestError::TimedOut, RequestError::Network("x".into())] {
        let streams = vec![stream("file.mp4", Protocol::File, HEIGHT)];
        let test = Test::new(Fake { most: 3000, ..Fake::new(streams) });
        let id = test.add("1");
        test.until(|test| test.site.requests.load(Relaxed) > 0).await;
        *test.site.down.lock().unwrap() = vec![error; 40];
        let words = "No connection. It continues by itself";
        test.until(|test| crate::words::download(&test.get(id)) == words).await;
        let done = test.until_done(id).await;
        assert_eq!(contents(&done.file).0, 30);
    }
}

#[tokio::test(start_paused = true)]
async fn gives_up_if_the_site_stays_away() {
    let test = Test::new(Fake::new(vec![stream("file.mp4", Protocol::File, HEIGHT)]));
    *test.site.down.lock().unwrap() = vec![RequestError::TimedOut; 1000];
    let id = test.add("1");
    let start = Instant::now();
    let mut changes = test.core.download_changes();
    let wait = async {
        while !matches!(test.get(id).state, DownloadState::Failed(_)) {
            changes.next().await;
        }
    };
    tokio::select! {
        () = test.core.run_downloads() => {}
        () = wait => {}
    }
    let hours = start.elapsed().as_secs_f32() / 3600.0;
    assert!((1.0..1.1).contains(&hours), "{hours}");
}

/// PornHub has two kinds of servers, and names one of them by chance.
#[tokio::test(start_paused = true)]
async fn keeps_what_is_there_if_the_parts_differ() {
    let fake = |kinds| Fake {
        // The playlist and one part.
        uses: 2,
        kinds,
        ..Fake::new(vec![stream("", Protocol::Hls, HEIGHT)])
    };
    let mut kinds = vec!["av1.m3u8"; TRIES_FOR_SAME as usize + 1];
    kinds[0] = "ts.m3u8";
    let test = Test::new(fake(kinds.clone()));
    let done = test.until_done(test.add("1")).await;
    assert_eq!(contents(&done.file).0, 30);
    // Three parts, and as many of the other kind in between as it allows.
    assert_eq!(test.site.link.load(Relaxed), 2 * kinds.len() + 1);
}

#[tokio::test(start_paused = true)]
async fn starts_again_if_the_same_parts_never_come_back() {
    let test =
        Test::new(Fake { uses: 2, ..Fake::new(vec![stream("ts.m3u8", Protocol::Hls, HEIGHT)]) });
    let id = test.add("1");
    test.until(|test| test.site.requests.load(Relaxed) > 2).await;
    let streams = vec![stream("av1.m3u8", Protocol::Hls, HEIGHT)];
    let site = Arc::new(Fake::new(streams));
    let core = Core::with_sites(vec![site.clone()], test.core.library().clone());
    let test = Test { core, site, folder: test.folder };
    let done = test.until_done(id).await;
    assert_eq!(contents(&done.file), (30, 0, 3.0));
    assert_eq!(test.site.link.load(Relaxed), TRIES_FOR_SAME as usize + 1);
}

#[tokio::test(start_paused = true)]
async fn keeps_a_file_if_the_site_leaves_it_out() {
    let streams = vec![stream("file.mp4", Protocol::File, HEIGHT)];
    let test = Test::new(Fake { most: 3000, ..Fake::new(streams.clone()) });
    let id = test.add("1");
    // During the first request, so the library doesn't know how much is there.
    test.until(|test| matches!(test.get(id).state, DownloadState::Running { received: 1.., .. }))
        .await;
    let part = test.folder.path().join(".Video 1 [1].part");
    let before = part.metadata().unwrap().len();
    assert!(before >= 3000);

    // Another run of the app.
    let site = Arc::new(Fake { kinds: vec!["", "", "file.mp4"], most: 3000, ..Fake::new(streams) });
    let core = Core::with_sites(vec![site.clone()], test.core.library().clone());
    let test = Test { core, site, folder: test.folder };
    test.until(|test| test.site.requests.load(Relaxed) > 0).await;
    assert!(part.metadata().unwrap().len() >= before);
    let done = test.until_done(id).await;
    assert_eq!(contents(&done.file).0, 30);
    let requests = test.site.requests.load(Relaxed) as usize;
    assert!(requests <= (FILE.len() - before as usize).div_ceil(3000), "{requests}");
}
