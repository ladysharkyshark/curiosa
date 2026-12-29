//! Export and import.

use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use serde::{Deserialize, Serialize};

use super::{
    Library, LibraryError, PlaylistId, Result, Subscription, find_video, put_video, read_video,
    video_columns,
};
use super::{niches, playlists, subscriptions};
use crate::types::{CreatorItem, Niche, VideoItem};
use crate::{SiteCreator, SiteNiche, SiteVideo};

const VERSION: u32 = 1;

/// What an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// Videos in the history that were not there, or were watched before.
    pub history: u32,
    /// Creators that were not followed.
    pub subscriptions: u32,
    /// Niches that were not followed.
    pub niches: u32,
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
    /// Files from before this existed don't have it.
    #[serde(default)]
    niches: Vec<ExportedNiche>,
    #[serde(default)]
    playlists: Vec<ExportedPlaylist>,
    /// What someone marked as AI, or as not AI. Files from before this existed don't have it.
    #[serde(default)]
    ai_marks: Vec<ExportedAiMark>,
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
    /// The same.
    #[serde(default)]
    short: bool,
}

#[derive(Serialize, Deserialize)]
struct ExportedSubscription {
    site: String,
    creator: ExportedCreator,
    since: i64,
}

#[derive(Serialize, Deserialize)]
struct ExportedNiche {
    site: String,
    id: String,
    name: String,
    picture: Option<String>,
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
        Self { site, id, title, thumbnail, duration, height, uploaded, creator }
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
    /// The history, subscriptions, niches, playlists and marks for AI as JSON, without the settings and pictures.
    pub fn export(&self) -> Result<String> {
        let mut state = self.lock();
        // All of it from the same moment.
        let db = state.db.transaction()?;
        let sql = concat!(
            "SELECT at, position, state, watched, short, ",
            video_columns!(),
            " FROM history JOIN videos ON videos.key = video
              LEFT JOIN creators ON creators.key = videos.creator ORDER BY at, video"
        );
        let history = collect(&db, sql, [], |row| {
            Ok(ExportedWatched {
                video: read_video(row)?.0.into(),
                at: row.get("at")?,
                position: row.get("position")?,
                state: row.get("state")?,
                watched: row.get("watched")?,
                short: row.get("short")?,
            })
        })?;
        let sql = "SELECT site, id, name, avatar, since FROM subscriptions
                   JOIN creators ON creators.key = creator ORDER BY since, creator";
        let subscriptions = collect(&db, sql, [], |row| {
            let SiteCreator { site, item } = subscriptions::read_creator(row)?;
            Ok(ExportedSubscription { site, creator: item.into(), since: row.get("since")? })
        })?;
        let sql = "SELECT site, id, name, picture, since FROM niches ORDER BY since, site, id";
        let niches = collect(&db, sql, [], |row| {
            let SiteNiche { site, item: Niche { id, name, picture, .. } } = niches::read(row)?;
            Ok(ExportedNiche { site, id, name, picture, since: row.get("since")? })
        })?;
        let playlists = collect(&db, "SELECT key, name FROM playlists ORDER BY key", [], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let sql = concat!(
            "SELECT ",
            video_columns!(),
            " FROM playlist_videos JOIN videos ON videos.key = video
              LEFT JOIN creators ON creators.key = videos.creator
              WHERE playlist = ?1 ORDER BY position"
        );
        let playlists = playlists.into_iter().map(|(key, name)| {
            let videos = collect(&db, sql, [key], |row| Ok(read_video(row)?.0.into()))?;
            let watch_later = key == PlaylistId::WATCH_LATER.0;
            Ok(ExportedPlaylist { name, watch_later, videos })
        });
        let playlists = playlists.collect::<Result<_>>()?;
        let sql = "SELECT site, of_creator, id, by_hand FROM ai_marks WHERE by_hand IS NOT NULL";
        let ai_marks = collect(&db, sql, [], |row| {
            let (site, of_creator) = (row.get(0)?, row.get(1)?);
            Ok(ExportedAiMark { site, of_creator, id: row.get(2)?, ai: row.get(3)? })
        })?;
        let export = Export {
            curiosa_library: VERSION,
            history,
            subscriptions,
            niches,
            playlists,
            ai_marks,
        };
        // Only fails for types that JSON cannot have.
        serde_json::to_string_pretty(&export).map_err(LibraryError::NotAnExport)
    }

    /// Adds everything from [`export`](Self::export) to what is there. Playlists with the same name
    /// become one, the history keeps what was watched last, and marks for AI that are already here stay.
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
            for ExportedWatched { video, at, position, state, watched, short } in export.history {
                let video = keep_known(change, &video.into())?;
                let sql = "INSERT INTO history (video, at, position, state, watched, short)
                           VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                           ON CONFLICT (video) DO UPDATE SET
                               at = excluded.at, position = excluded.position, state = excluded.state
                           WHERE excluded.at > at";
                let (position, state) = (position.max(0), state.clamp(0, 2));
                let at = at.clamp(0, now);
                let values = [video, at, position, state, i64::from(watched), i64::from(short)];
                imported.history += change.prepare_cached(sql)?.execute(values)? as u32;
                // Whichever device was later: watched once is watched, and an ordinary video stays one.
                let sql = "UPDATE history SET watched = watched OR ?2, short = short AND ?3
                           WHERE video = ?1";
                change.prepare_cached(sql)?.execute(params![video, watched, short])?;
            }
            for ExportedSubscription { site, creator, since } in export.subscriptions {
                let creator = SiteCreator { site, item: creator.into() };
                let new = subscriptions::add(change, &creator, since.clamp(0, now))?;
                imported.subscriptions += u32::from(new);
            }
            for ExportedNiche { site, id, name, picture, since } in export.niches {
                let (description, members, videos) = (None, None, None);
                let item = Niche { id, name, picture, description, members, videos };
                let new = niches::add(change, &SiteNiche { site, item }, since.clamp(0, now))?;
                imported.niches += u32::from(new);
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
                    let video = keep_known(change, &video.into())?;
                    imported.playlist_videos +=
                        u32::from(playlists::add(change, playlist, video)?);
                }
            }
            for ExportedAiMark { site, of_creator, id, ai } in export.ai_marks {
                // What someone said on this device stays.
                let sql = "INSERT INTO ai_marks (site, of_creator, id, by_hand) VALUES (?1, ?2, ?3, ?4)
                           ON CONFLICT DO UPDATE SET by_hand = excluded.by_hand WHERE by_hand IS NULL";
                change.prepare_cached(sql)?.execute(params![site, of_creator, id, ai])?;
            }
            Ok(imported)
        })
    }

    /// Deletes everything that [`export`](Self::export) has: history, playlists, subscriptions, niches and
    /// marks. Settings, logins and downloads stay.
    pub fn delete_everything(&self) -> Result<()> {
        self.clear_history()?;
        self.clear_ai_marks()?;
        for Subscription { creator, .. } in self.subscriptions()? {
            self.unsubscribe(&creator.site, &creator.item.id)?;
        }
        for niche in self.followed_niches()? {
            self.unfollow_niche(&niche.site, &niche.item.id)?;
        }
        for playlist in self.playlists()? {
            if playlist.id != PlaylistId::WATCH_LATER {
                self.delete_playlist(playlist.id)?;
                continue;
            }
            while let rows = self.playlist(playlist.id, None)?.rows
                && !rows.is_empty()
            {
                for row in rows {
                    self.remove_from_playlist(playlist.id, &row.video.site, &row.video.item.id)?;
                }
            }
        }
        Ok(())
    }
}

/// The key of a video, which is only added if it is not there. What is there can be newer.
fn keep_known(change: &Connection, video: &SiteVideo) -> Result<i64> {
    match find_video(change, &video.site, &video.item.id)? {
        Some(key) => Ok(key),
        None => put_video(change, video),
    }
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
