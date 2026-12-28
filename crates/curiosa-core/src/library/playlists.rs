use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};

use super::{
    Cursor, Library, LibraryError, Page, Result, find_video, put_video, read_video, video_columns,
};
use crate::{SiteVideo, l10n};

/// Which playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlaylistId(pub i64);

impl PlaylistId {
    /// The one that is always there.
    pub const WATCH_LATER: Self = Self(1);
}

/// A playlist in the list of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    /// Stays the same when it is renamed.
    pub id: PlaylistId,
    /// In English for [`PlaylistId::WATCH_LATER`], so an app may show its own words.
    pub name: String,
    /// How many videos it has.
    pub videos: u32,
    /// Of all videos together, as far as that is known.
    pub length: Duration,
    /// The first video, for its picture.
    pub first: Option<SiteVideo>,
}

/// A video in a playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistVideo {
    /// The video.
    pub video: SiteVideo,
    /// Whether the site no longer has it.
    pub gone: bool,
}

impl Library {
    /// All playlists. "Watch later" is the first, and then the oldest.
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let ai = self.ai_filter();
        let state = self.lock();
        let sql = format!(
            "SELECT playlists.key, playlists.name, count(videos.key), coalesce(sum(duration), 0)
             FROM playlists LEFT JOIN (playlist_videos JOIN videos ON videos.key = video
                 LEFT JOIN creators ON creators.key = videos.creator)
             ON playlist = playlists.key{ai}
             GROUP BY playlists.key ORDER BY playlists.key"
        );
        let mut query = state.db.prepare_cached(&sql)?;
        let rows = query.query_map([], |row| {
            let id = PlaylistId(row.get(0)?);
            // The library has its name in English.
            let own_name = id == PlaylistId::WATCH_LATER;
            Ok(Playlist {
                id,
                name: if own_name { l10n().watch_later() } else { row.get(1)? },
                videos: row.get(2)?,
                length: Duration::from_secs(row.get::<_, i64>(3)?.try_into().unwrap_or(0)),
                first: None,
            })
        })?;
        let mut playlists = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let sql = format!(
            "SELECT {} FROM playlist_videos JOIN videos ON videos.key = video
             LEFT JOIN creators ON creators.key = videos.creator
             WHERE playlist = ?1{ai} ORDER BY position LIMIT 1",
            video_columns!()
        );
        let mut first = state.db.prepare_cached(&sql)?;
        for playlist in &mut playlists {
            playlist.first =
                first.query_row([playlist.id.0], |row| Ok(read_video(row)?.0)).optional()?;
        }
        Ok(playlists)
    }

    /// Makes an empty playlist.
    pub fn create_playlist(&self, name: &str) -> Result<PlaylistId> {
        self.write(|change, _| create(change, name))
    }

    /// Gives a playlist another name.
    pub fn rename_playlist(&self, playlist: PlaylistId, name: &str) -> Result<()> {
        self.write(|change, _| {
            check(change, playlist)?;
            if playlist == PlaylistId::WATCH_LATER {
                return Err(LibraryError::BuiltIn);
            }
            let sql = "UPDATE playlists SET name = ?2 WHERE key = ?1";
            change.execute(sql, params![playlist.0, name])?;
            Ok(())
        })
    }

    /// Deletes a playlist.
    pub fn delete_playlist(&self, playlist: PlaylistId) -> Result<()> {
        if playlist == PlaylistId::WATCH_LATER {
            return Err(LibraryError::BuiltIn);
        }
        self.delete(|change| {
            change.execute("DELETE FROM playlists WHERE key = ?1", [playlist.0])?;
            Ok(())
        })
    }

    /// The videos of a playlist, in its order.
    pub fn playlist(
        &self,
        playlist: PlaylistId,
        cursor: Option<Cursor>,
    ) -> Result<Page<PlaylistVideo>> {
        // Cursors count down, and positions up.
        let sql = format!(
            "SELECT -position, 0, {} FROM playlist_videos JOIN videos ON videos.key = video
             LEFT JOIN creators ON creators.key = videos.creator
             WHERE playlist = ?4 AND position > -?1 AND ?2 >= 0{ai} ORDER BY position LIMIT ?3",
            video_columns!(),
            ai = self.ai_filter()
        );
        self.page(&sql, cursor, &[&playlist.0], |row| {
            let (video, gone) = read_video(row)?;
            Ok(PlaylistVideo { video, gone })
        })
    }

    /// The playlists that have a video.
    pub fn playlists_with(&self, site: &str, id: &str) -> Result<Vec<PlaylistId>> {
        let sql = "SELECT playlist FROM playlist_videos JOIN videos ON videos.key = video
                   WHERE site = ?1 AND id = ?2 ORDER BY playlist";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let ids = query.query_map([site, id], |row| Ok(PlaylistId(row.get(0)?)))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a video to the end of a playlist, if it is not in it already.
    pub fn add_to_playlist(&self, playlist: PlaylistId, video: &SiteVideo) -> Result<()> {
        self.write(|change, _| {
            check(change, playlist)?;
            add(change, playlist, put_video(change, video)?).map(drop)
        })
    }

    /// Takes a video out of a playlist.
    pub fn remove_from_playlist(&self, playlist: PlaylistId, site: &str, id: &str) -> Result<()> {
        self.delete(|change| {
            let sql = "DELETE FROM playlist_videos WHERE playlist = ?1
                       AND video = (SELECT key FROM videos WHERE site = ?2 AND id = ?3)";
            change.execute(sql, params![playlist.0, site, id])?;
            Ok(())
        })
    }

    /// Moves a video, so that `index` others are before it. Hidden ones don't count.
    pub fn move_in_playlist(
        &self,
        playlist: PlaylistId,
        site: &str,
        id: &str,
        index: usize,
    ) -> Result<()> {
        let sql = format!(
            "SELECT video, 1{} FROM playlist_videos JOIN videos ON videos.key = video
             LEFT JOIN creators ON creators.key = videos.creator
             WHERE playlist = ?1 ORDER BY position",
            self.ai_filter()
        );
        self.write(|change, _| {
            let mut query = change.prepare_cached(&sql)?;
            let videos = query.query_map([playlist.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let mut videos = videos.collect::<rusqlite::Result<Vec<(i64, bool)>>>()?;
            let video = find_video(change, site, id)?;
            // It can be gone, for example because it was removed in another window.
            let Some(from) = videos.iter().position(|(other, _)| Some(*other) == video) else {
                return Ok(());
            };
            let video = videos.remove(from);
            let visible = videos.iter().enumerate().filter(|(_, (_, visible))| *visible);
            let to = visible.map(|(place, _)| place).nth(index).unwrap_or(videos.len());
            videos.insert(to, video);
            let sql = "UPDATE playlist_videos SET position = ?3 WHERE playlist = ?1 AND video = ?2";
            let mut update = change.prepare_cached(sql)?;
            for (position, (video, _)) in videos.into_iter().enumerate() {
                update.execute([playlist.0, video, position as i64])?;
            }
            Ok(())
        })
    }
}

fn check(change: &Connection, playlist: PlaylistId) -> Result<()> {
    let mut query = change.prepare_cached("SELECT 1 FROM playlists WHERE key = ?1")?;
    if query.exists([playlist.0])? { Ok(()) } else { Err(LibraryError::NoPlaylist) }
}

pub fn create(change: &Connection, name: &str) -> Result<PlaylistId> {
    change.execute("INSERT INTO playlists (name) VALUES (?1)", [name])?;
    Ok(PlaylistId(change.last_insert_rowid()))
}

/// Adds a video by its key, and returns whether it was not in it.
pub fn add(change: &Connection, playlist: PlaylistId, video: i64) -> Result<bool> {
    let sql = "INSERT INTO playlist_videos (playlist, video, position)
               SELECT ?1, ?2, coalesce(max(position) + 1, 0) FROM playlist_videos
               WHERE playlist = ?1
               ON CONFLICT DO NOTHING";
    Ok(change.prepare_cached(sql)?.execute([playlist.0, video])? > 0)
}
