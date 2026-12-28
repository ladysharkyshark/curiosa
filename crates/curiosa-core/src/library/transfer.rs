//! Export and import.

use rusqlite::{Connection, OptionalExtension, Params, Row};
use serde::{Deserialize, Serialize};

use super::{
    Library, LibraryError, PlaylistId, Result, find_video, put_video, read_video, video_columns,
};
use super::{ai, playlists, subscriptions, taste};
use crate::types::{CreatorItem, VideoItem};
use crate::{SiteCreator, SiteVideo};

const VERSION: u32 = 1;

/// What an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// Videos in the history that were not there, or were watched before.
    pub history: u32,
    /// Creators that were not followed.
    pub subscriptions: u32,
    /// Videos that were not in the playlists.
    pub playlist_videos: u32,
}

/// The whole file. Reading one ignores fields that it doesn't know.
#[derive(Serialize, Deserialize)]
struct Export {
    /// Says what this is, and changes when old versions cannot read it.
    curiosa_library: u32,
    #[serde(default)]
    history: Vec<ExportedWatched>,
    #[serde(default)]
    subscriptions: Vec<ExportedSubscription>,
    #[serde(default)]
    playlists: Vec<ExportedPlaylist>,
    /// What someone marked as AI, or as not AI. Files from before this existed don't have it.
    #[serde(default)]
    ai_marks: Vec<ExportedAiMark>,
    /// The same.
    #[serde(default)]
    not_interested: Vec<ExportedNotInterested>,
}

#[derive(Serialize, Deserialize)]
struct ExportedNotInterested {
    video: ExportedVideo,
    at: i64,
}

#[derive(Serialize, Deserialize)]
struct ExportedAiMark {
    site: String,
    /// Whether it is about a creator, and not a video.
    of_creator: bool,
    id: String,
    ai: bool,
}

#[derive(Serialize, Deserialize)]
struct ExportedWatched {
    video: ExportedVideo,
    /// In milliseconds, like everything here.
    at: i64,
    position: i64,
    state: i64,
    /// Files from before this existed don't have it.
    #[serde(default)]
    watched: bool,
    /// How much of it played, also only in newer files. Older ones only say where it was.
    #[serde(default)]
    played: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct ExportedSubscription {
    site: String,
    creator: ExportedCreator,
    since: i64,
}

#[derive(Serialize, Deserialize)]
struct ExportedPlaylist {
    name: String,
    #[serde(default)]
    watch_later: bool,
    videos: Vec<ExportedVideo>,
}

#[derive(Serialize, Deserialize)]
struct ExportedVideo {
    site: String,
    id: String,
    title: String,
    thumbnail: Option<String>,
    duration: Option<u32>,
    height: Option<u32>,
    uploaded: Option<u64>,
    creator: Option<ExportedCreator>,
    /// From its page, for recommendations.
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    performers: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct ExportedCreator {
    id: String,
    name: String,
    avatar: Option<String>,
}

impl From<CreatorItem> for ExportedCreator {
    fn from(CreatorItem { id, name, avatar, .. }: CreatorItem) -> Self {
        Self { id, name, avatar }
    }
}

impl From<ExportedCreator> for CreatorItem {
    fn from(ExportedCreator { id, name, avatar }: ExportedCreator) -> Self {
        Self { id, name, avatar, ai: false }
    }
}

impl From<SiteVideo> for ExportedVideo {
    fn from(SiteVideo { site, item }: SiteVideo) -> Self {
        let VideoItem { id, title, thumbnail, duration, height, uploaded, creator, .. } = item;
        let creator = creator.map(Into::into);
        let (tags, performers) = (vec![], vec![]);
        Self { site, id, title, thumbnail, duration, height, uploaded, creator, tags, performers }
    }
}

impl From<ExportedVideo> for SiteVideo {
    fn from(video: ExportedVideo) -> Self {
        let item = VideoItem {
            id: video.id,
            title: video.title,
            thumbnail: video.thumbnail,
            preview: None,
            animation: None,
            watched: None,
            duration: video.duration,
            height: video.height,
            views: None,
            rating: None,
            uploaded: video.uploaded,
            creator: video.creator.map(Into::into),
            ai: false,
        };
        Self { site: video.site, item }
    }
}

impl Library {
    /// The history, subscriptions, playlists and marks as JSON, without the settings and pictures.
    pub fn export(&self) -> Result<String> {
        let mut state = self.lock();
        // All of it from the same moment.
        let db = state.db.transaction()?;
        let sql = concat!(
            "SELECT video, at, position, state, watched, played, ",
            video_columns!(),
            " FROM history JOIN videos ON videos.key = video
              LEFT JOIN creators ON creators.key = videos.creator ORDER BY at, video"
        );
        let history = collect(&db, sql, [], |row| {
            Ok(ExportedWatched {
                video: with_page(&db, row.get("video")?, read_video(row)?.0)?,
                at: row.get("at")?,
                position: row.get("position")?,
                state: row.get("state")?,
                watched: row.get("watched")?,
                played: Some(row.get("played")?),
            })
        })?;
        let sql = "SELECT site, id, name, avatar, since FROM subscriptions
                   JOIN creators ON creators.key = creator ORDER BY since, creator";
        let subscriptions = collect(&db, sql, [], |row| {
            let SiteCreator { site, item } = subscriptions::read_creator(row)?;
            Ok(ExportedSubscription { site, creator: item.into(), since: row.get("since")? })
        })?;
        let playlists = collect(&db, "SELECT key, name FROM playlists ORDER BY key", [], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let sql = concat!(
            "SELECT video, ",
            video_columns!(),
            " FROM playlist_videos JOIN videos ON videos.key = video
              LEFT JOIN creators ON creators.key = videos.creator
              WHERE playlist = ?1 ORDER BY position"
        );
        let playlists = playlists.into_iter().map(|(key, name)| {
            let videos = collect(&db, sql, [key], |row| {
                with_page(&db, row.get("video")?, read_video(row)?.0)
            })?;
            let watch_later = key == PlaylistId::WATCH_LATER.0;
            Ok(ExportedPlaylist { name, watch_later, videos })
        });
        let playlists = playlists.collect::<Result<_>>()?;
        let sql = "SELECT site, of_creator, id, by_hand FROM ai_marks WHERE by_hand IS NOT NULL";
        let ai_marks = collect(&db, sql, [], |row| {
            let (site, of_creator) = (row.get(0)?, row.get(1)?);
            Ok(ExportedAiMark { site, of_creator, id: row.get(2)?, ai: row.get(3)? })
        })?;
        let sql = concat!(
            "SELECT video, at, ",
            video_columns!(),
            " FROM not_interested JOIN videos ON videos.key = video
              LEFT JOIN creators ON creators.key = videos.creator ORDER BY at, video"
        );
        let not_interested = collect(&db, sql, [], |row| {
            let video = with_page(&db, row.get("video")?, read_video(row)?.0)?;
            Ok(ExportedNotInterested { video, at: row.get("at")? })
        })?;
        let export = Export {
            curiosa_library: VERSION,
            history,
            subscriptions,
            playlists,
            ai_marks,
            not_interested,
        };
        // Only fails for types that JSON cannot have.
        serde_json::to_string_pretty(&export).map_err(LibraryError::NotAnExport)
    }

    /// Adds everything from [`export`](Self::export) to what is there. Playlists with the same name
    /// become one, and the history keeps what was watched last.
    pub fn import(&self, export: &str) -> Result<Imported> {
        // First only this, because a newer version can look different.
        #[derive(Deserialize)]
        struct Version {
            curiosa_library: u32,
        }
        let version: Version = serde_json::from_str(export).map_err(LibraryError::NotAnExport)?;
        if version.curiosa_library > VERSION {
            return Err(LibraryError::Newer);
        }
        let export: Export = serde_json::from_str(export).map_err(LibraryError::NotAnExport)?;

        self.write(|change, now| {
            let mut imported = Imported::default();
            for ExportedWatched { video, at, position, state, watched, played } in export.history {
                let video = keep_known(change, video)?;
                let sql = "INSERT INTO history (video, at, position, state, watched, played)
                           VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                           ON CONFLICT (video) DO UPDATE SET
                               at = excluded.at, position = excluded.position, state = excluded.state,
                               watched = watched OR excluded.watched,
                               played = max(played, excluded.played)
                           WHERE excluded.at > at";
                let (position, state) = (position.max(0), state.clamp(0, 2));
                // The same guess as for libraries from before.
                let played = played.unwrap_or(position.min(300_000) / 2).max(0);
                let values =
                    [video, at.clamp(0, now), position, state, i64::from(watched), played];
                imported.history += change.prepare_cached(sql)?.execute(values)? as u32;
            }
            for ExportedSubscription { site, creator, since } in export.subscriptions {
                let creator = SiteCreator { site, item: creator.into() };
                let new = subscriptions::add(change, &creator, since.clamp(0, now))?;
                imported.subscriptions += u32::from(new);
            }
            for ExportedPlaylist { name, watch_later, videos } in export.playlists {
                let sql = "SELECT key FROM playlists WHERE name = ?1 AND key != 1 LIMIT 1";
                let same = change.query_row(sql, [&name], |row| Ok(PlaylistId(row.get(0)?)));
                let playlist = match same.optional()? {
                    _ if watch_later => PlaylistId::WATCH_LATER,
                    Some(playlist) => playlist,
                    None => playlists::create(change, &name)?,
                };
                for video in videos {
                    let video = keep_known(change, video)?;
                    imported.playlist_videos +=
                        u32::from(playlists::add(change, playlist, video)?);
                }
            }
            for ExportedAiMark { site, of_creator, id, ai } in export.ai_marks {
                ai::mark_by_hand(change, &site, of_creator, &id, ai)?;
            }
            for ExportedNotInterested { video, at } in export.not_interested {
                let video = keep_known(change, video)?;
                let sql = "INSERT INTO not_interested (video, at) VALUES (?1, ?2)
                           ON CONFLICT DO NOTHING";
                change.prepare_cached(sql)?.execute([video, at.clamp(0, now)])?;
            }
            Ok(imported)
        })
    }
}

/// A video with what its page said.
fn with_page(db: &Connection, key: i64, video: SiteVideo) -> rusqlite::Result<ExportedVideo> {
    let list = |sql| -> rusqlite::Result<Vec<String>> {
        let mut query = db.prepare_cached(sql)?;
        query.query_map([key], |row| row.get(0))?.collect()
    };
    let tags = list("SELECT tag FROM tags WHERE video = ?1 ORDER BY tag")?;
    let performers = list("SELECT name FROM performers WHERE video = ?1 ORDER BY name")?;
    Ok(ExportedVideo { tags, performers, ..video.into() })
}

/// The key of a video, which is only added if it is not there. What is there can be newer.
fn keep_known(change: &Connection, mut video: ExportedVideo) -> Result<i64> {
    let (tags, performers) =
        (std::mem::take(&mut video.tags), std::mem::take(&mut video.performers));
    let video = SiteVideo::from(video);
    let key = match find_video(change, &video.site, &video.item.id)? {
        Some(key) => key,
        None => put_video(change, &video)?,
    };
    if !change.prepare_cached("SELECT 1 FROM tags WHERE video = ?1")?.exists([key])? {
        taste::learn(change, key, &tags, &performers)?;
    }
    Ok(key)
}

fn collect<T>(
    db: &Connection,
    sql: &str,
    parameters: impl Params,
    read: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut query = db.prepare_cached(sql)?;
    Ok(query.query_map(parameters, read)?.collect::<rusqlite::Result<_>>()?)
}
