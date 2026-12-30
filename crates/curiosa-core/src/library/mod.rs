//! What someone keeps on this device: history, subscriptions, playlists and settings.

mod ai;
mod answers;
mod downloads;
mod history;
mod logins;
mod niches;
mod playlists;
mod plugins;
mod refusals;
mod settings;
mod subscriptions;
mod transfer;
mod watched_there;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};

pub use ai::HidingList;
pub use answers::{Asked, Permit, Question};
pub use downloads::{Download, DownloadId, DownloadState, Job, Saved, SavedFile};
pub use history::{Progress, Seen, Watched};
pub use logins::Login;
pub(crate) use logins::Secret;
pub use playlists::{Playlist, PlaylistId, PlaylistVideo};
pub use plugins::{FileRow, InstalledRow, RepoRow};
pub use settings::{Settings, Share};
pub use subscriptions::{NewVideo, Subscription};
pub use transfer::Imported;

use crate::types::{CreatorItem, Error as SiteError, Timestamp, Video, VideoItem};
use crate::{CallError, SiteCreator, SiteVideo};

/// How many rows a page has.
const PAGE: usize = 50;

/// Every version of the database, as the change from the one before. Released ones never change.
const VERSIONS: &[&str] = &[
    include_str!("version1.sql"),
    include_str!("version2.sql"),
    include_str!("version3.sql"),
    include_str!("version4.sql"),
    include_str!("version5.sql"),
    include_str!("version6.sql"),
    include_str!("version7.sql"),
    include_str!("version8.sql"),
    include_str!("version9.sql"),
    include_str!("version10.sql"),
    include_str!("version11.sql"),
    include_str!("version12.sql"),
    include_str!("version13.sql"),
];

/// The database. Cheap to clone, and all clones are the same database.
///
/// Its functions block, but only for some milliseconds. Videos stay in it as long as a list has them.
///
/// While it is [incognito](Self::set_incognito), it keeps nothing new, whoever asks.
#[derive(Clone)]
pub struct Library(Arc<Mutex<State>>);

struct State {
    db: Connection,
    incognito: bool,
    settings: Settings,
    /// How many videos sites have, and which plugin said so. Not in the database.
    sizes: HashMap<String, (u64, Option<u64>)>,
    /// Milliseconds since 1970. The tests have a clock of their own.
    clock: Box<dyn Fn() -> i64 + Send>,
}

/// Why the library did not do something.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LibraryError {
    /// It keeps nothing while it is incognito.
    #[error("nothing is saved while incognito")]
    Incognito,
    /// "Watch later" keeps its name, and is always there.
    #[error("this playlist is built in")]
    BuiltIn,
    /// It was deleted.
    #[error("there is no such playlist")]
    NoPlaylist,
    /// A newer version of the app has used this database, or made this export.
    #[error("this is from a newer version of Curiosa")]
    Newer,
    /// The file to import is something else, or damaged.
    #[error("this is not an export from Curiosa: {0}")]
    NotAnExport(serde_json::Error),
    /// The folder of the database cannot be used.
    #[error("could not open the library: {0}")]
    File(#[from] std::io::Error),
    /// The disk is full, or the database is damaged.
    #[error("the library has a problem: {0}")]
    Database(#[from] rusqlite::Error),
}

type Result<T, E = LibraryError> = std::result::Result<T, E>;

/// A part of a long list.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    /// In the order of the list.
    pub rows: Vec<T>,
    /// Gets the next part, if there is one.
    pub next: Option<Cursor>,
}

/// Where a part of a list starts. It stays right when rows before it come or go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor(i64, i64);

impl Library {
    /// Opens the database, or creates it. Only this user can read it.
    pub fn open(file: &Path) -> Result<Self> {
        if let Some(folder) = file.parent() {
            create_folder(folder)?;
        }
        create_file(file)?;
        Self::new(Connection::open(file)?)
    }

    /// A library that is gone when it is dropped.
    pub fn in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory()?)
    }

    fn new(mut db: Connection) -> Result<Self> {
        // Another window of the app can be busy with it.
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        // A power cut can lose the last seconds, but does not damage it.
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        // Someone who deletes their history doesn't want it to stay in the file.
        db.pragma_update(None, "secure_delete", true)?;
        // SQLite only knows the upper and lower case of English letters.
        let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
        db.create_scalar_function("lowercase", 1, flags, |context| {
            Ok(context.get::<Option<String>>(0)?.map(|text| text.to_lowercase()))
        })?;

        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = change.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let version = usize::try_from(version).map_err(|_| LibraryError::Newer)?;
        for sql in VERSIONS.get(version..).ok_or(LibraryError::Newer)? {
            change.execute_batch(sql)?;
        }
        change.pragma_update(None, "user_version", VERSIONS.len() as i64)?;
        if version == 0 {
            // Said here, because the libraries of people who used the app before must not have it.
            let mut settings = Settings::default();
            settings.set_wants_welcome(true);
            settings::save(&change, &settings)?;
        }
        let clock = || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, millis);
        answers::delete_old(&change, clock())?;
        change.commit()?;

        let settings = settings::load(&db)?;
        let clock = Box::new(clock);
        let sizes = HashMap::new();
        Ok(Self(Arc::new(Mutex::new(State { db, incognito: false, settings, sizes, clock }))))
    }

    /// While this is on, nothing new is kept: watching leaves no trace, and adding something fails
    /// with [`LibraryError::Incognito`]. What was kept before stays readable, and can be deleted.
    ///
    /// Changes of the settings last until it is turned off. It is always off at the start.
    pub fn set_incognito(&self, incognito: bool) -> Result<()> {
        let mut state = self.lock();
        if state.incognito && !incognito {
            state.settings = settings::load(&state.db)?;
        }
        state.incognito = incognito;
        Ok(())
    }

    /// Whether nothing new is kept.
    pub fn incognito(&self) -> bool {
        self.lock().incognito
    }

    /// Takes what a site says about a video, and corrects the rows that have it. [`Core::video`]
    /// does this.
    ///
    /// [`Core::video`]: crate::Core::video
    pub(crate) fn looked_up(
        &self,
        site: &str,
        id: &str,
        found: std::result::Result<&Video, &CallError>,
    ) -> Result<()> {
        if let Ok(video) = found {
            self.found_ai_on_page(site, id, &video.item)?;
            self.found_ai(site, &video.related)?;
        }
        self.unless_incognito(|change, _| {
            let Some(key) = find_video(change, site, id)? else { return Ok(()) };
            match found {
                Ok(video) => {
                    let mut item = video.item.clone();
                    // Some sites know a video by several IDs.
                    item.id = id.into();
                    put_video(change, &SiteVideo { site: site.into(), item })?;
                }
                Err(CallError::Site(SiteError::NotFound)) => {
                    change.execute("UPDATE videos SET gone = 1 WHERE key = ?1", [key])?;
                }
                // This says nothing about the video.
                Err(_) => {}
            }
            Ok(())
        })
    }

    /// Updates the name and picture of a creator that a list has.
    pub(crate) fn looked_up_creator(&self, creator: &SiteCreator) -> Result<()> {
        self.found_ai_creator(&creator.site, &creator.item)?;
        self.unless_incognito(|change, _| {
            match find_creator(change, &creator.site, &creator.item.id)? {
                Some(_) => put_creator(change, &creator.site, &creator.item).map(drop),
                None => Ok(()),
            }
        })
    }

    /// Keeps the picture of a video that a list has, because the addresses of pictures expire.
    pub(crate) fn save_picture(&self, site: &str, id: &str, picture: &[u8]) -> Result<()> {
        self.unless_incognito(|change, _| {
            if let Some(video) = find_video(change, site, id)? {
                let sql = "INSERT OR REPLACE INTO pictures (video, bytes) VALUES (?1, ?2)";
                change.prepare_cached(sql)?.execute(params![video, picture])?;
            }
            Ok(())
        })
    }

    /// Whether any list has this video.
    pub(crate) fn has_video(&self, site: &str, id: &str) -> Result<bool> {
        Ok(find_video(&self.lock().db, site, id)?.is_some())
    }

    /// The picture of a video, if it was kept.
    pub(crate) fn picture(&self, site: &str, id: &str) -> Result<Option<Vec<u8>>> {
        let sql = "SELECT bytes FROM pictures JOIN videos ON videos.key = video
                   WHERE site = ?1 AND id = ?2";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        Ok(query.query_row([site, id], |row| row.get(0)).optional()?)
    }

    /// About how many videos a site has, if it is known.
    pub(crate) fn size(&self, site: &str) -> Option<u64> {
        self.lock().sizes.get(site)?.1
    }

    /// Whether this [`build`](crate::Site::build) of a plugin said how many videos the site has, or failed
    /// to, since the app started.
    pub(crate) fn asked_for_size(&self, site: &str, plugin: u64) -> bool {
        self.lock().sizes.get(site).is_some_and(|(build, _)| *build == plugin)
    }

    pub(crate) fn set_size(&self, site: &str, plugin: u64, size: Option<u64>) {
        self.lock().sizes.insert(site.into(), (plugin, size));
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing is left half done after a panic, because SQLite rolls it back.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes something, or fails if it is incognito. The change also gets the time.
    ///
    /// Everything that adds data goes through here.
    fn write<T>(&self, change: impl FnOnce(&Transaction, i64) -> Result<T>) -> Result<T> {
        let mut state = self.lock();
        if state.incognito {
            return Err(LibraryError::Incognito);
        }
        let now = (state.clock)();
        state.change(|transaction| change(transaction, now))
    }

    /// Moves its clock on, and stops it there.
    #[cfg(test)]
    pub(crate) fn wait(&self, time: Duration) {
        let mut state = self.lock();
        let now = (state.clock)() + millis(time);
        state.clock = Box::new(move || now);
    }

    /// Stops its clock at the start of the next second.
    #[cfg(test)]
    pub(crate) fn wait_for_whole_second(&self) {
        let now = self.now() + 1;
        self.lock().clock = Box::new(move || millis(Duration::from_secs(now)));
    }

    /// The time in seconds.
    pub(crate) fn now(&self) -> Timestamp {
        timestamp((self.lock().clock)())
    }

    /// For what happens by itself, such as history. Does nothing if it is incognito.
    fn unless_incognito<T: Default>(
        &self,
        change: impl FnOnce(&Transaction, i64) -> Result<T>,
    ) -> Result<T> {
        match self.write(change) {
            Err(LibraryError::Incognito) => Ok(T::default()),
            result => result,
        }
    }

    /// Changes what is already there, so this also works while it is incognito.
    fn update<T>(&self, change: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        self.lock().change(change)
    }

    /// Only deletes, so this also works while it is incognito.
    fn delete<T>(&self, change: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut state = self.lock();
        let result = state.change(|transaction| {
            let result = change(transaction)?;
            transaction.execute_batch(include_str!("unused.sql"))?;
            Ok(result)
        })?;
        // Otherwise the deleted rows stay in the file next to the database for a while. This fails
        // while another window reads, and then happens later.
        state.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(result)
    }

    /// Gets a page with SQL that takes the cursor as its first two parameters and the limit as its
    /// third, and returns the cursor of each row in its first two columns.
    fn page<T>(
        &self,
        sql: &str,
        cursor: Option<Cursor>,
        more: &[&dyn rusqlite::ToSql],
        read: impl Fn(&Row) -> rusqlite::Result<T>,
    ) -> Result<Page<T>> {
        let state = self.lock();
        let Cursor(first, second) = cursor.unwrap_or(Cursor(i64::MAX, i64::MAX));
        let limit = PAGE as i64 + 1;
        let mut parameters: Vec<&dyn rusqlite::ToSql> = vec![&first, &second, &limit];
        parameters.extend(more);
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query
            .query_map(&*parameters, |row| Ok((Cursor(row.get(0)?, row.get(1)?), read(row)?)))?;
        let mut rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let more = rows.len() > PAGE;
        rows.truncate(PAGE);
        let next = rows.last().filter(|_| more).map(|(cursor, _)| *cursor);
        Ok(Page { rows: rows.into_iter().map(|(_, row)| row).collect(), next })
    }
}

impl State {
    fn change<T>(&mut self, change: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let transaction = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&transaction)?;
        transaction.commit()?;
        Ok(result)
    }
}

#[cfg(unix)]
pub fn create_folder(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

#[cfg(unix)]
fn create_file(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // SQLite gives its other files the same mode.
    std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(file).map(drop)
}

#[cfg(not(unix))]
pub fn create_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)
}

#[cfg(not(unix))]
fn create_file(_: &Path) -> std::io::Result<()> {
    Ok(())
}

fn millis(time: Duration) -> i64 {
    time.as_millis().try_into().unwrap_or(i64::MAX)
}

fn duration(millis: i64) -> Duration {
    Duration::from_millis(millis.try_into().unwrap_or(0))
}

fn timestamp(millis: i64) -> Timestamp {
    duration(millis).as_secs()
}

/// The columns that [`read_video`] reads. The tables are `videos` and `creators`, and both have to be
/// joined.
macro_rules! video_columns {
    () => {
        "videos.site AS site, videos.id AS id, title, thumbnail, duration, videos.height AS height, uploaded, gone, \
         creators.id AS creator_id, creators.name AS creator_name, creators.avatar AS avatar"
    };
}
use video_columns;

/// Reads the columns of [`video_columns`], and whether the video is gone from its site.
fn read_video(row: &Row) -> rusqlite::Result<(SiteVideo, bool)> {
    let creator = match row.get("creator_id")? {
        // The library has its own rows about AI.
        Some(id) => Some(CreatorItem {
            id,
            name: row.get("creator_name")?,
            avatar: row.get("avatar")?,
            ai: false,
        }),
        None => None,
    };
    let item = VideoItem {
        id: row.get("id")?,
        title: row.get("title")?,
        thumbnail: row.get("thumbnail")?,
        preview: None,
        animation: None,
        duration: row.get("duration")?,
        height: row.get("height")?,
        // These would be out of date.
        views: None,
        rating: None,
        watched: None,
        uploaded: row.get::<_, Option<i64>>("uploaded")?.and_then(|time| time.try_into().ok()),
        creator,
        ai: false,
    };
    Ok((SiteVideo { site: row.get("site")?, item }, row.get("gone")?))
}

/// The key of a video.
fn find_video(change: &Connection, site: &str, id: &str) -> Result<Option<i64>> {
    let mut query = change.prepare_cached("SELECT key FROM videos WHERE site = ?1 AND id = ?2")?;
    Ok(query.query_row([site, id], |row| row.get(0)).optional()?)
}

/// The key of a creator.
fn find_creator(change: &Connection, site: &str, id: &str) -> Result<Option<i64>> {
    let mut query =
        change.prepare_cached("SELECT key FROM creators WHERE site = ?1 AND id = ?2")?;
    Ok(query.query_row([site, id], |row| row.get(0)).optional()?)
}

/// Adds a video, or updates it with everything that is known now. Returns its key.
fn put_video(change: &Connection, video: &SiteVideo) -> Result<i64> {
    let SiteVideo { site, item } = video;
    let creator = match &item.creator {
        Some(creator) => Some(put_creator(change, site, creator)?),
        None => None,
    };
    let sql = "INSERT INTO videos (site, id, title, thumbnail, duration, height, uploaded, creator)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
               ON CONFLICT (site, id) DO UPDATE SET
                   title = excluded.title,
                   thumbnail = coalesce(excluded.thumbnail, thumbnail),
                   duration = coalesce(excluded.duration, duration),
                   height = coalesce(excluded.height, height),
                   uploaded = coalesce(excluded.uploaded, uploaded),
                   creator = coalesce(excluded.creator, creator),
                   gone = 0
               RETURNING key";
    let uploaded = item.uploaded.and_then(|time| i64::try_from(time).ok());
    let values = params![
        site,
        item.id,
        item.title,
        item.thumbnail,
        item.duration,
        item.height,
        uploaded,
        creator
    ];
    Ok(change.prepare_cached(sql)?.query_row(values, |row| row.get(0))?)
}

/// Adds a creator, or updates it. Returns its key.
fn put_creator(change: &Connection, site: &str, creator: &CreatorItem) -> Result<i64> {
    let sql = "INSERT INTO creators (site, id, name, avatar) VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT (site, id) DO UPDATE SET
                   name = excluded.name, avatar = coalesce(excluded.avatar, avatar)
               RETURNING key";
    let values = params![site, creator.id, creator.name, creator.avatar];
    Ok(change.prepare_cached(sql)?.query_row(values, |row| row.get(0))?)
}

#[cfg(test)]
mod tests;
