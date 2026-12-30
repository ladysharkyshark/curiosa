use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use super::*;
use crate::testing::{item, niche};

const HOUR: i64 = 3_600_000;

/// A library, and its clock in milliseconds.
fn library() -> (Library, Arc<AtomicI64>) {
    let library = Library::in_memory().unwrap();
    let time = Arc::new(AtomicI64::new(1_800_000_000_000));
    let clock = time.clone();
    library.lock().clock = Box::new(move || clock.load(Relaxed));
    (library, time)
}

fn video(id: &str) -> SiteVideo {
    SiteVideo { site: "a".into(), item: item(id) }
}

fn creator(id: &str) -> CreatorItem {
    CreatorItem { id: id.into(), name: format!("Creator {id}"), avatar: None, ai: false }
}

fn site_creator(id: &str) -> SiteCreator {
    SiteCreator { site: "a".into(), item: creator(id) }
}

fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn history(library: &Library, words: &str) -> Vec<String> {
    let page = library.history(words, None).unwrap();
    page.rows.into_iter().map(|row| row.video.item.id).collect()
}

fn playlist(library: &Library, id: PlaylistId) -> Vec<String> {
    let page = library.playlist(id, None).unwrap();
    page.rows.into_iter().map(|row| row.video.item.id).collect()
}

fn new_videos(library: &Library, creator: Option<(&str, &str)>) -> Vec<(String, bool)> {
    let page = library.new_videos(creator, None).unwrap();
    page.rows.into_iter().map(|row| (row.video.item.id, row.new)).collect()
}

fn count(library: &Library, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    library.lock().db.query_row(&sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn carries_on_where_it_was() {
    let (library, time) = library();
    let watch = |id: &str, position| {
        time.fetch_add(HOUR, Relaxed);
        library.open_video(&video(id)).unwrap();
        library.watched_to("a", id, seconds(position), Some(seconds(600))).unwrap();
    };
    watch("looked at", 5);
    watch("middle", 300);
    watch("later", 200);
    watch("end", 580);
    assert_eq!(library.open_video(&video("looked at")).unwrap(), None);
    assert_eq!(library.open_video(&video("end")).unwrap(), None);
    assert!(library.progress("a", "end").unwrap().unwrap().finished);

    let unfinished = library.unfinished(None).unwrap();
    let ids: Vec<_> = unfinished.rows.iter().map(|row| row.video.item.id.as_str()).collect();
    assert_eq!(ids, ["later", "middle"]);
    // The site did not say it.
    assert_eq!(unfinished.rows[0].video.item.duration, Some(600));
    assert_eq!(library.open_video(&video("middle")).unwrap(), Some(seconds(300)));
    assert_eq!(library.unfinished(None).unwrap().rows[0].video.item.id, "middle");
}

#[test]
fn a_long_video_ends_shortly_before_its_end() {
    let (library, _) = library();
    library.open_video(&video("1")).unwrap();
    let finished = |position| {
        library.watched_to("a", "1", seconds(position), Some(seconds(7200))).unwrap();
        library.progress("a", "1").unwrap().unwrap().finished
    };
    assert!(!finished(7000));
    assert!(finished(7150));
}

#[test]
fn counts_as_watched_near_the_end() {
    let (library, _) = library();
    let seen = |site: &str, id: &str| {
        library.seen().unwrap().has(&SiteVideo { site: site.into(), ..video(id) })
    };
    let play = |id: &str, position, length: Option<u64>| {
        library.watched_to("a", id, seconds(position), length.map(seconds)).unwrap()
    };
    for id in ["1", "2", "3"] {
        library.open_video(&video(id)).unwrap();
    }
    assert!(!play("1", 1079, Some(1200)));
    assert!(!seen("a", "1"));
    assert!(play("1", 1080, Some(1200)));
    // It stays watched, also when someone starts again.
    library.open_video(&video("1")).unwrap();
    assert!(play("1", 0, Some(1200)));
    assert!(seen("a", "1"));
    // Another site can have the same ID.
    assert!(!seen("b", "1"));
    assert!(play("2", 20, Some(20)));
    assert!(!play("3", 5000, None));
    assert!(!play("3", 0, Some(0)));

    library.forget("a", "1").unwrap();
    assert!(!seen("a", "1") && seen("a", "2"));
    library.set_incognito(true).unwrap();
    assert!(!play("4", 60, Some(60)));
    assert!(!seen("a", "4"));
}

#[test]
fn history_in_pages() {
    let (library, time) = library();
    for number in 0..120 {
        // Some at the same time.
        time.fetch_add(number % 2, Relaxed);
        library.open_video(&video(&number.to_string())).unwrap();
    }
    let (mut ids, mut cursor, mut pages) = (Vec::new(), None, 0);
    loop {
        let page = library.history("", cursor).unwrap();
        ids.extend(page.rows.into_iter().map(|row| row.video.item.id));
        pages += 1;
        // Deleting what was already shown must not skip others.
        library.forget("a", ids.last().unwrap()).unwrap();
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let expected: Vec<_> = (0..120).rev().map(|number| number.to_string()).collect();
    assert_eq!((ids, pages), (expected, 3));
}

#[test]
fn searches_the_history() {
    let (library, _) = library();
    let mut one = video("1");
    one.item.title = "ÄRGER im Büro 100%".into();
    one.item.creator = Some(creator("x"));
    library.open_video(&one).unwrap();
    library.open_video(&video("2")).unwrap();
    assert_eq!(history(&library, "ärger BÜRO"), ["1"]);
    assert_eq!(history(&library, "creator büro"), ["1"]);
    assert_eq!(history(&library, "%"), ["1"]);
    assert_eq!(history(&library, "büro video"), Vec::<String>::new());
    assert_eq!(history(&library, "  ").len(), 2);
}

#[test]
fn deleting_the_history_leaves_nothing() {
    let (library, _) = library();
    let mut one = video("1");
    one.item.creator = Some(creator("x"));
    library.open_video(&one).unwrap();
    library.save_picture("a", "1", b"picture").unwrap();
    library.open_video(&video("2")).unwrap();
    library.add_to_playlist(PlaylistId::WATCH_LATER, &video("2")).unwrap();
    library.clear_history().unwrap();
    assert_eq!(count(&library, "history"), 0);
    assert_eq!((count(&library, "pictures"), count(&library, "creators")), (0, 0));
    // The playlist still needs this one.
    assert_eq!(count(&library, "videos"), 1);
    // It still plays, but someone doesn't want it to come back.
    library.watched_to("a", "2", seconds(100), None).unwrap();
    assert_eq!(count(&library, "history"), 0);
}

#[test]
fn deleted_text_is_not_in_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("new/library.db");
    let library = Library::open(&file).unwrap();
    let mut secret = video("1");
    secret.item.title = "a very secret title".into();
    library.open_video(&secret).unwrap();
    let found = || {
        let files = std::fs::read_dir(file.parent().unwrap()).unwrap();
        let mut files = files.map(|file| std::fs::read(file.unwrap().path()).unwrap());
        files.any(|bytes| bytes.windows(11).any(|part| part == b"very secret"))
    };
    assert!(found());
    library.clear_history().unwrap();
    assert!(!found());
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_files() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("library.db");
    let library = Library::open(&file).unwrap();
    library.open_video(&video("1")).unwrap();
    let files: Vec<_> = std::fs::read_dir(folder.path()).unwrap().map(Result::unwrap).collect();
    assert!(files.len() > 1, "the log is a file of its own");
    for file in files {
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600, "{file:?}");
    }
}

#[test]
fn incognito_keeps_nothing() {
    let (library, _) = library();
    library.open_video(&video("before")).unwrap();
    library.watched_to("a", "before", seconds(100), Some(seconds(600))).unwrap();
    library.subscribe(&site_creator("x")).unwrap();
    let before = library.export().unwrap();
    let tables = ["videos", "creators", "pictures", "subscription_videos", "settings"];
    let counts = || tables.map(|table| count(&library, table));
    let counts_before = counts();

    library.set_incognito(true).unwrap();
    // It still carries on, but doesn't move.
    assert_eq!(library.open_video(&video("before")).unwrap(), Some(seconds(100)));
    library.watched_to("a", "before", seconds(200), Some(seconds(600))).unwrap();
    library.open_video(&video("new")).unwrap();
    library.save_picture("a", "before", b"picture").unwrap();
    library.change_settings(|settings| settings.volume = 0.5).unwrap();
    assert_eq!(library.settings().volume, 0.5);
    let later = PlaylistId::WATCH_LATER;
    let refused = [
        library.subscribe(&site_creator("y")),
        library.checked(&site_creator("x"), &[item("1")]).map(drop),
        library.mark_seen("a", "1"),
        library.mark_all_seen(None),
        library.create_playlist("p").map(drop),
        library.rename_playlist(later, "p"),
        library.add_to_playlist(later, &video("1")),
        library.move_in_playlist(later, "a", "1", 0),
        library.import(&before).map(drop),
    ];
    for result in refused {
        assert!(matches!(result, Err(LibraryError::Incognito)), "{result:?}");
    }
    assert_eq!(library.export().unwrap(), before);
    assert_eq!(counts(), counts_before);

    // Deleting leaves no trace, so it works.
    library.forget("a", "before").unwrap();
    assert!(history(&library, "").is_empty());
    library.set_incognito(false).unwrap();
    assert_eq!(library.settings().volume, 1.0);
}

#[test]
fn shorts_have_a_history_of_their_own() {
    let shorts = |library: &Library| -> Vec<String> {
        let page = library.shorts_history("", None).unwrap();
        page.rows.into_iter().map(|row| row.video.item.id).collect()
    };
    let (library, time) = library();
    library.open_video(&video("1")).unwrap();
    time.fetch_add(HOUR, Relaxed);
    library.watched_short(&video("2"), Some(seconds(20))).unwrap();
    // This one is in the history already, and stays where it is.
    library.watched_short(&video("1"), Some(seconds(20))).unwrap();
    assert_eq!(history(&library, ""), ["1"]);
    assert_eq!(shorts(&library), ["2"]);
    assert_eq!(library.hidden_in(HidingList::ShortsHistory).unwrap(), 0);
    let seen = library.seen().unwrap();
    assert!(seen.has(&video("1")) && seen.has(&video("2")));
    assert!(library.unfinished(None).unwrap().rows.is_empty());

    // Both parts are exported.
    let new = Library::in_memory().unwrap();
    new.import(&library.export().unwrap()).unwrap();
    assert_eq!((history(&new, ""), shorts(&new)), (vec!["1".into()], vec!["2".into()]));

    // Someone who opens it from another list watches it as an ordinary video.
    new.open_video(&video("2")).unwrap();
    assert!(shorts(&new).is_empty());
    assert_eq!(history(&new, "").len(), 2);

    library.clear_shorts_history().unwrap();
    assert!(shorts(&library).is_empty());
    assert_eq!(history(&library, ""), ["1"]);
    library.change_settings(|settings| settings.history_paused = true).unwrap();
    library.watched_short(&video("3"), None).unwrap();
    assert!(shorts(&library).is_empty());
}

#[test]
fn the_history_can_be_paused() {
    let (library, _) = library();
    library.open_video(&video("1")).unwrap();
    library.change_settings(|settings| settings.history_paused = true).unwrap();
    library.open_video(&video("2")).unwrap();
    library.watched_to("a", "1", seconds(100), None).unwrap();
    assert_eq!(history(&library, ""), ["1"]);
    assert_eq!(library.progress("a", "1").unwrap().unwrap().position, Duration::ZERO);
    library.add_to_playlist(PlaylistId::WATCH_LATER, &video("2")).unwrap();
}

#[test]
fn playlists_keep_their_order() {
    let (library, _) = library();
    let id = library.create_playlist("Mine").unwrap();
    for number in ["1", "2", "3", "2"] {
        let mut video = video(number);
        video.item.duration = Some(60);
        library.add_to_playlist(id, &video).unwrap();
    }
    assert_eq!(playlist(&library, id), ["1", "2", "3"]);
    library.move_in_playlist(id, "a", "3", 0).unwrap();
    assert_eq!(playlist(&library, id), ["3", "1", "2"]);
    library.move_in_playlist(id, "a", "3", 99).unwrap();
    library.move_in_playlist(id, "a", "missing", 0).unwrap();
    assert_eq!(playlist(&library, id), ["1", "2", "3"]);
    library.remove_from_playlist(id, "a", "2").unwrap();
    library.add_to_playlist(id, &video("4")).unwrap();
    assert_eq!(playlist(&library, id), ["1", "3", "4"]);
    assert_eq!(library.playlists_with("a", "4").unwrap(), [id]);

    library.rename_playlist(id, "Ours").unwrap();
    let playlists = library.playlists().unwrap();
    assert_eq!(playlists[0].id, PlaylistId::WATCH_LATER);
    assert_eq!((playlists[0].videos, &playlists[0].first), (0, &None));
    assert_eq!((playlists[1].name.as_str(), playlists[1].videos), ("Ours", 3));
    assert_eq!(playlists[1].length, seconds(120));
    assert_eq!(playlists[1].first.as_ref().unwrap().item.id, "1");

    library.delete_playlist(id).unwrap();
    assert_eq!(count(&library, "videos"), 0);
    let gone = library.add_to_playlist(id, &video("1"));
    assert!(matches!(gone, Err(LibraryError::NoPlaylist)));
    let later = PlaylistId::WATCH_LATER;
    assert!(matches!(library.delete_playlist(later), Err(LibraryError::BuiltIn)));
    assert!(matches!(library.rename_playlist(later, "x"), Err(LibraryError::BuiltIn)));
}

#[test]
fn long_playlists_have_pages() {
    let (library, _) = library();
    let id = PlaylistId::WATCH_LATER;
    for number in 0..60 {
        library.add_to_playlist(id, &video(&number.to_string())).unwrap();
    }
    let first = library.playlist(id, None).unwrap();
    let second = library.playlist(id, first.next).unwrap();
    assert_eq!((first.rows.len(), second.rows.len(), second.next), (50, 10, None));
    assert_eq!(second.rows[0].video.item.id, "50");
}

#[test]
fn only_later_videos_are_new() {
    let (library, time) = library();
    let x = site_creator("x");
    library.subscribe(&x).unwrap();
    let check = |ids: &[&str]| {
        time.fetch_add(HOUR, Relaxed);
        let videos: Vec<_> = ids.iter().map(|id| item(id)).collect();
        library.checked(&x, &videos).unwrap()
    };
    assert_eq!(check(&["3", "2", "1"]), 0);
    assert!(new_videos(&library, None).is_empty());
    assert_eq!(check(&["5", "4", "3", "2"]), 2);
    // 5 was deleted, so older ones move up.
    assert_eq!(check(&["4", "3", "2", "1", "0"]), 0);
    assert_eq!(check(&["6", "4", "3", "2", "1"]), 1);
    let new = |ids: [(&str, bool); 3]| ids.map(|(id, new)| (id.to_owned(), new)).to_vec();
    assert_eq!(new_videos(&library, None), new([("6", true), ("5", true), ("4", true)]));
    // More than fits on a page.
    assert_eq!(check(&["9", "8", "7"]), 3);

    library.open_video(&video("6")).unwrap();
    library.mark_seen("a", "9").unwrap();
    assert_eq!(library.subscriptions().unwrap()[0].new, 4);
    library.mark_all_seen(Some(("a", "someone else"))).unwrap();
    assert_eq!(library.subscriptions().unwrap()[0].new, 4);
    library.mark_all_seen(Some(("a", "x"))).unwrap();
    assert_eq!(library.subscriptions().unwrap()[0].new, 0);
    assert_eq!(new_videos(&library, Some(("a", "x"))).len(), 6);
    assert!(new_videos(&library, Some(("a", "y"))).is_empty());

    library.unsubscribe("a", "x").unwrap();
    assert!(!library.is_subscribed("a", "x").unwrap());
    assert_eq!((count(&library, "videos"), count(&library, "creators")), (1, 0));
    assert_eq!(library.checked(&x, &[item("1")]).unwrap(), 0);
}

#[test]
fn finds_new_videos_of_everyone_in_one_list() {
    let (library, time) = library();
    let by =
        |id: &str, creator| VideoItem { creator: Some(site_creator(creator).item), ..item(id) };
    let read = |videos: &[VideoItem]| {
        time.fetch_add(HOUR, Relaxed);
        library.feed_read("a", videos).unwrap()
    };
    library.subscribe_from_account(&[site_creator("x"), site_creator("y")]).unwrap();
    library.checked(&site_creator("x"), &[item("x1")]).unwrap();
    // The first time, nothing is new, and one page is enough.
    let first = [by("x2", "x"), by("z1", "z"), by("y1", "y")];
    assert!(library.feed_is_complete("a", &first).unwrap());
    assert_eq!(read(&first), 0);
    assert!(!library.feed_is_complete("a", &[by("x4", "x"), by("x3", "x")]).unwrap());
    // y wasn't checked itself yet, and nobody follows z here. What comes last is older.
    let second = [by("x3", "x"), by("y2", "y"), by("z2", "z"), by("x2", "x"), by("x0", "x")];
    assert!(library.feed_is_complete("a", &second).unwrap());
    assert_eq!(read(&second), 1);
    assert_eq!(read(&second), 0);
    assert_eq!(new_videos(&library, None), [("x3".to_owned(), true)]);
    assert_eq!(library.checked(&site_creator("x"), &[item("x3"), item("x2")]).unwrap(), 0);
}

#[test]
fn checks_creators_rarely_if_the_list_has_them() {
    let (library, time) = library();
    library.subscribe_from_account(&[site_creator("x")]).unwrap();
    library.subscribe(&site_creator("y")).unwrap();
    for creator in ["x", "y"] {
        library.checked(&site_creator(creator), &[item(creator)]).unwrap();
    }
    time.fetch_add(HOUR, Relaxed);
    let due = || {
        let next = library.unchecked("a", library.now(), 0).unwrap();
        next.map(|creator| creator.item.id)
    };
    assert_eq!(due().as_deref(), Some("y"));
    library.tried(&site_creator("y")).unwrap();
    // The list should have had this one.
    library.checked(&site_creator("x"), &[item("missed"), item("x")]).unwrap();
    library.tried(&site_creator("x")).unwrap();
    time.fetch_add(HOUR, Relaxed);
    library.tried(&site_creator("y")).unwrap();
    assert_eq!(library.unchecked("a", library.now() - 1, 0).unwrap(), Some(site_creator("x")));
}

#[test]
fn two_creators_can_have_the_same_video() {
    let (library, time) = library();
    for creator in ["x", "y"] {
        library.subscribe(&site_creator(creator)).unwrap();
        library.checked(&site_creator(creator), &[item("old")]).unwrap();
    }
    for creator in ["x", "y"] {
        time.fetch_add(HOUR, Relaxed);
        library.checked(&site_creator(creator), &[item("both"), item("old")]).unwrap();
    }
    assert_eq!(new_videos(&library, None), [("both".to_owned(), true)]);
    library.mark_seen("a", "both").unwrap();
    assert_eq!(new_videos(&library, None), [("both".to_owned(), false)]);
}

#[test]
fn follows_niches() {
    let (library, _) = library();
    let names = || -> Vec<String> {
        let all = library.followed_niches().unwrap();
        all.into_iter().map(|niche| niche.item.name).collect()
    };
    for (site, id) in [("a", "two"), ("a", "One"), ("b", "two")] {
        library.follow_niche(&niche(site, id)).unwrap();
    }
    assert_eq!(names(), ["One", "two", "two"]);
    assert_eq!(library.follow_from_account(&[niche("a", "two"), niche("a", "new")]).unwrap(), 1);
    library.unfollow_niche("a", "two").unwrap();
    assert!(!library.follows_niche("a", "two").unwrap());
    assert!(library.follows_niche("b", "two").unwrap(), "that is another site");
    let mut renamed = niche("b", "two");
    renamed.item.name = "Zwei".into();
    library.looked_up_niche(&renamed).unwrap();
    assert_eq!(names(), ["new", "One", "Zwei"]);
    library.set_incognito(true).unwrap();
    let refused = library.follow_niche(&niche("a", "secret"));
    assert!(matches!(refused, Err(LibraryError::Incognito)));
}

#[test]
fn import_merges() {
    let (old, time) = library();
    old.open_video(&video("both")).unwrap();
    old.watched_to("a", "both", seconds(50), Some(seconds(55))).unwrap();
    old.open_video(&video("only old")).unwrap();
    old.subscribe(&site_creator("x")).unwrap();
    old.follow_niche(&niche("a", "n")).unwrap();
    let mine = old.create_playlist("Mine").unwrap();
    old.add_to_playlist(mine, &video("1")).unwrap();
    old.add_to_playlist(mine, &video("2")).unwrap();
    old.add_to_playlist(PlaylistId::WATCH_LATER, &video("3")).unwrap();
    let export = old.export().unwrap();

    let (new, new_time) = library();
    // The same into an empty one.
    new_time.store(time.load(Relaxed) + HOUR, Relaxed);
    let all = Imported { history: 2, subscriptions: 1, niches: 1, playlist_videos: 3 };
    assert_eq!(new.import(&export).unwrap(), all);
    assert_eq!(new.export().unwrap(), export);
    assert!(new.seen().unwrap().has(&video("both")));
    // Again, nothing changes.
    assert_eq!(new.import(&export).unwrap(), Imported::default());
    let settings = new.settings();
    new.delete_everything().unwrap();
    assert_eq!(new.settings(), settings);
    assert_eq!(new.import(&export).unwrap(), all, "nothing was left");
    assert_eq!(new.export().unwrap(), export);

    // What is newer here stays.
    let mut renamed = video("both");
    renamed.item.title = "New title".into();
    new.open_video(&renamed).unwrap();
    new.watched_to("a", "both", seconds(99), None).unwrap();
    let mine = new.playlists().unwrap()[1].id;
    new.remove_from_playlist(mine, "a", "1").unwrap();
    let one = Imported { playlist_videos: 1, ..Imported::default() };
    assert_eq!(new.import(&export).unwrap(), one);
    assert_eq!(playlist(&new, mine), ["2", "1"]);
    assert_eq!(new.progress("a", "both").unwrap().unwrap().position, seconds(99));
    assert_eq!(new.history("title", None).unwrap().rows[0].video.item.title, "New title");
}

/// A video is watched until someone deletes it from the history, on whichever device that was.
#[test]
fn import_keeps_what_was_watched_anywhere() {
    let (old, time) = library();
    old.open_video(&video("1")).unwrap();
    old.watched_to("a", "1", seconds(100), Some(seconds(100))).unwrap();
    let export = old.export().unwrap();

    let (new, new_time) = library();
    new_time.store(time.load(Relaxed) + HOUR, Relaxed);
    new.open_video(&video("1")).unwrap();
    new.watched_to("a", "1", seconds(30), Some(seconds(100))).unwrap();
    new.import(&export).unwrap();
    assert!(new.seen().unwrap().has(&video("1")));
    assert_eq!(new.progress("a", "1").unwrap().unwrap().position, seconds(30));
}

/// The settings say that an import replaces nothing.
#[test]
fn import_keeps_marks_for_ai() {
    let (old, _) = library();
    old.mark_ai(&video("1"), true).unwrap();
    old.mark_ai(&video("2"), true).unwrap();
    let (new, _) = library();
    new.mark_ai(&video("1"), false).unwrap();
    let before = new.export().unwrap();
    new.import(&old.export().unwrap()).unwrap();
    let after = new.export().unwrap();
    assert!(before.contains(r#""ai": false"#));
    assert!(after.contains(r#""ai": false"#) && after.contains(r#""ai": true"#), "{after}");
}

#[test]
fn refuses_other_files() {
    let (library, _) = library();
    for wrong in ["", "[]", "{}", r#"{"curiosa_library":1,"history":[{}]}"#] {
        assert!(matches!(library.import(wrong), Err(LibraryError::NotAnExport(_))), "{wrong}");
    }
    let newer = library.import(r#"{"curiosa_library":2,"history":"other"}"#);
    assert!(matches!(newer, Err(LibraryError::Newer)));
}

#[test]
fn stays_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("library.db");
    let library = Library::open(&file).unwrap();
    library.open_video(&video("1")).unwrap();
    library.change_settings(|settings| settings.max_height = Some(720)).unwrap();
    drop(library);
    let library = Library::open(&file).unwrap();
    assert_eq!(history(&library, ""), ["1"]);
    assert_eq!(library.settings().max_height, Some(720));

    library.lock().db.pragma_update(None, "user_version", 99).unwrap();
    drop(library);
    assert!(matches!(Library::open(&file), Err(LibraryError::Newer)));
}

/// Until someone goes past it, also after a restart. An older library never wants one.
#[test]
fn only_new_libraries_want_a_welcome() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("library.db");
    for _ in 0..2 {
        assert!(Library::open(&file).unwrap().settings().wants_welcome());
    }
    let library = Library::open(&file).unwrap();
    library.change_settings(|settings| settings.set_wants_welcome(false)).unwrap();
    assert_eq!(library.settings(), Settings::default());
    drop(library);
    assert!(!Library::open(&file).unwrap().settings().wants_welcome());

    let old = folder.path().join("old.db");
    let db = Connection::open(&old).unwrap();
    db.execute_batch(VERSIONS[0]).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    drop(db);
    assert!(!Library::open(&old).unwrap().settings().wants_welcome());
}

#[test]
fn updates_what_the_site_says() {
    let (library, _) = library();
    library.open_video(&video("1")).unwrap();
    library.looked_up("a", "1", Err(&CallError::TimedOut)).unwrap();
    assert!(!library.history("", None).unwrap().rows[0].gone);
    library.looked_up("a", "1", Err(&SiteError::NotFound.into())).unwrap();
    library.looked_up("a", "2", Err(&SiteError::NotFound.into())).unwrap();
    assert!(library.history("", None).unwrap().rows[0].gone);
    assert_eq!(count(&library, "videos"), 1);
}

#[test]
fn answers_have_a_limit() {
    let (library, time) = library();
    let asked = |id: usize| Asked {
        site: "a".into(),
        plugin: 1,
        question: Question::Creator(id.to_string()),
        cursor: None,
    };
    let answer = "a".repeat(1_000_000);
    for id in 0..30 {
        time.fetch_add(1, Relaxed);
        let permit = library.permit(&asked(id).question).unwrap().unwrap();
        library.keep(&asked(id), &answer, permit).unwrap();
    }
    // The last ones, with the quotes around them.
    assert_eq!(count(&library, "answers"), 19);
    assert!(library.answer::<String>(&asked(10)).unwrap().is_none());
    assert!(library.answer::<String>(&asked(11)).unwrap().is_some());
    // Old ones go with the next change.
    time.fetch_add(24 * HOUR, Relaxed);
    let permit = library.permit(&asked(0).question).unwrap().unwrap();
    library.keep(&asked(0), &"new", permit).unwrap();
    assert_eq!(count(&library, "answers"), 1);
}

fn ai(id: &str) -> VideoItem {
    VideoItem { ai: true, ..item(id) }
}

fn show_ai(library: &Library) {
    library.change_settings(|settings| settings.hide_ai = false).unwrap();
}

#[test]
fn what_someone_marks_counts_more_than_the_site() {
    let (library, _) = library();
    library.found_ai("a", [&ai("1"), &item("2")]).unwrap();
    // Lists don't always say it, and other sites have the same IDs.
    assert!(library.is_ai(&video("1")) && !library.is_ai(&video("2")));
    assert!(!library.is_ai(&SiteVideo { site: "b".into(), ..video("1") }));
    library.mark_ai(&video("1"), false).unwrap();
    library.mark_ai(&video("2"), true).unwrap();
    assert!(!library.is_ai(&SiteVideo { site: "a".into(), item: ai("1") }));
    assert!(library.is_ai(&video("2")) && library.hides(&video("2")));
    show_ai(&library);
    assert!(library.is_ai(&video("2")) && !library.hides(&video("2")));

    library.clear_ai_marks().unwrap();
    assert!(library.is_ai(&video("1")) && !library.is_ai(&video("2")));
    // It says what someone looked at.
    library.clear_history().unwrap();
    assert_eq!(count(&library, "ai_marks"), 0);
}

#[test]
fn everything_of_a_creator_can_be_ai() {
    let (library, _) = library();
    let by = |id: &str, who: CreatorItem| {
        let item = VideoItem { creator: Some(who), ..item(id) };
        SiteVideo { site: "a".into(), item }
    };
    let robot = CreatorItem { ai: true, ..creator("r") };
    library.found_ai("a", [&by("1", robot).item, &VideoItem { ..ai("2") }]).unwrap();
    assert!(library.is_ai(&by("3", creator("r"))));
    // A video says nothing about who uploaded it.
    library.found_ai("a", [&VideoItem { ai: true, ..by("4", creator("c")).item }]).unwrap();
    assert!(!library.is_ai_creator("a", &creator("c")));

    library.mark_ai(&video("3"), false).unwrap();
    assert!(!library.is_ai(&by("3", creator("r"))));
    library.mark_ai_creator(&site_creator("r"), false).unwrap();
    assert!(!library.is_ai(&by("1", creator("r"))));
    library.mark_ai_creator(&site_creator("c"), true).unwrap();
    assert!(library.is_ai(&by("5", creator("c"))));
}

#[test]
fn the_page_of_a_video_knows_best() {
    let (library, _) = library();
    library.found_ai("a", [&ai("1")]).unwrap();
    library.found_ai_on_page("a", "1", &item("other id")).unwrap();
    assert!(!library.is_ai(&video("1")));
    library.found_ai_on_page("a", "1", &ai("other id")).unwrap();
    assert!(library.is_ai(&video("1")));
}

#[test]
fn incognito_learns_nothing_about_ai() {
    let (library, _) = library();
    library.set_incognito(true).unwrap();
    assert_eq!(library.found_ai("a", [&ai("1")]).unwrap(), 0);
    assert!(library.mark_ai(&video("2"), true).is_err());
    assert_eq!(count(&library, "ai_marks"), 0);
    // What the site says at the video still hides it.
    assert!(library.hides(&SiteVideo { site: "a".into(), item: ai("1") }));
}

#[test]
fn the_history_hides_ai() {
    let (library, time) = library();
    for id in ["1", "2", "3"] {
        time.fetch_add(HOUR, Relaxed);
        library.open_video(&video(id)).unwrap();
        library.watched_to("a", id, seconds(100), Some(seconds(600))).unwrap();
    }
    library.mark_ai(&video("2"), true).unwrap();
    assert_eq!(history(&library, ""), ["3", "1"]);
    assert_eq!(history(&library, "video"), ["3", "1"]);
    assert_eq!(library.unfinished(None).unwrap().rows.len(), 2);
    assert_eq!(library.hidden_in(HidingList::History).unwrap(), 1);
    // It is only hidden.
    show_ai(&library);
    assert_eq!(history(&library, ""), ["3", "2", "1"]);
    assert_eq!(library.unfinished(None).unwrap().rows.len(), 3);
    assert_eq!(library.hidden_in(HidingList::History).unwrap(), 0);
}

#[test]
fn playlists_hide_ai() {
    let (library, _) = library();
    let list = PlaylistId::WATCH_LATER;
    for id in ["1", "2", "3", "4"] {
        let item = VideoItem { duration: Some(60), ..item(id) };
        library.add_to_playlist(list, &SiteVideo { site: "a".into(), item }).unwrap();
    }
    library.mark_ai(&video("1"), true).unwrap();
    library.mark_ai(&video("3"), true).unwrap();
    assert_eq!(playlist(&library, list), ["2", "4"]);
    let all = &library.playlists().unwrap()[0];
    assert_eq!((all.videos, all.length), (2, seconds(120)));
    assert_eq!(all.first.as_ref().unwrap().item.id, "2");
    assert_eq!(library.hidden_in(HidingList::Playlist(list)).unwrap(), 2);
    // The places are those of what is visible.
    library.move_in_playlist(list, "a", "4", 0).unwrap();
    assert_eq!(playlist(&library, list), ["4", "2"]);
    library.move_in_playlist(list, "a", "4", 1).unwrap();
    assert_eq!(playlist(&library, list), ["2", "4"]);
    show_ai(&library);
    assert_eq!(playlist(&library, list), ["1", "2", "3", "4"]);
}

#[test]
fn subscriptions_hide_ai() {
    let (library, _) = library();
    for id in ["c", "r"] {
        library.subscribe(&site_creator(id)).unwrap();
        library.checked(&site_creator(id), &[]).unwrap();
    }
    library.found_ai("a", [&ai("2")]).unwrap();
    // Only what can be seen is new.
    let videos = |ids: [&str; 2]| ids.map(item);
    assert_eq!(library.checked(&site_creator("c"), &videos(["2", "1"])).unwrap(), 1);
    let new = |library: &Library| {
        let all = library.subscriptions().unwrap();
        all.iter().map(|creator| creator.new).collect::<Vec<_>>()
    };
    assert_eq!(new(&library), [1, 0]);
    // The site doesn't say whose these are.
    library.mark_ai_creator(&site_creator("r"), true).unwrap();
    assert_eq!(library.checked(&site_creator("r"), &videos(["4", "3"])).unwrap(), 0);
    assert_eq!(new(&library), [1, 0]);
    assert_eq!(new_videos(&library, None), [("1".into(), true)]);
    assert_eq!(library.hidden_in(HidingList::NewVideos).unwrap(), 3);
    show_ai(&library);
    assert_eq!((new(&library), new_videos(&library, None).len()), (vec![2, 2], 4));
}

#[test]
fn marks_for_ai_can_be_exported() {
    let (from, _) = library();
    from.mark_ai(&video("1"), true).unwrap();
    from.mark_ai_creator(&site_creator("c"), false).unwrap();
    from.found_ai("a", [&ai("2")]).unwrap();
    let (to, _) = library();
    to.import(&from.export().unwrap()).unwrap();
    assert!(to.is_ai(&video("1")) && !to.is_ai(&video("2")));
    assert!(!to.is_ai_creator("a", &CreatorItem { ai: true, ..creator("c") }));
}
