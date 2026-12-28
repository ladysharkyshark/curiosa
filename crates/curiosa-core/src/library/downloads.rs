use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{
    Library, LibraryError, Result, find_video, put_video, read_video, timestamp, video_columns,
};
use crate::SiteVideo;
use crate::types::Timestamp;

const WAITING: i64 = 0;
const PAUSED: i64 = 1;
const FAILED: i64 = 2;
const DONE: i64 = 3;

/// Which download.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DownloadId(i64);

#[cfg(test)]
impl DownloadId {
    /// For tests of something else.
    pub(crate) fn any() -> Self {
        Self(0)
    }
}

/// A video that someone downloads, or has downloaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// Which one this is.
    pub id: DownloadId,
    /// What it is.
    pub video: SiteVideo,
    /// When it was added.
    pub at: Timestamp,
    /// The finished file, or where it will be.
    pub file: PathBuf,
    /// What it does now.
    pub state: DownloadState,
    /// The quality, once that is known.
    pub height: Option<u32>,
    /// The bytes of the finished file. Before that an estimate, once there is one.
    pub size: Option<u64>,
}

/// What a download does.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    /// Others come first, or [`Core::run_downloads`](crate::Core::run_downloads) does not run.
    Waiting,
    /// It gets data.
    Running {
        /// The bytes so far.
        received: u64,
        /// From 0 to 1, once the size is known.
        progress: Option<f32>,
        /// The bytes in a second.
        speed: u64,
        /// The seconds that are left, once that can be said.
        remaining: Option<u64>,
    },
    /// Everything is there, and becomes one file. This can take some seconds.
    Finishing,
    /// Someone stopped it.
    Paused,
    /// It gave up, for a reason that people can read.
    Failed(String),
    /// The file is finished.
    Done,
}

/// What is there of an unfinished download.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// Which of the streams it is.
    pub hls: bool,
    pub height: u32,
    pub codec: String,
    /// More than one if the sound is separate.
    pub files: Vec<SavedFile>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedFile {
    /// How many bytes are good.
    pub bytes: u64,
    /// How many there will be.
    pub total: Option<u64>,
    /// How many parts of the playlist these are.
    pub parts: usize,
    /// How many it has, and how many milliseconds long it is. It is another one if they differ.
    pub playlist: (usize, u64),
}

/// A download that has to be done.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: DownloadId,
    pub site: String,
    pub video: String,
    pub file: PathBuf,
    pub max_height: Option<u32>,
    pub saved: Option<Saved>,
}

impl Library {
    /// All downloads, the newest first. Without progress, which [`Core`](crate::Core) knows.
    pub(crate) fn downloads(&self) -> Result<Vec<Download>> {
        let sql = concat!(
            "SELECT downloads.key AS download, at, file, state, error, saved,
                 downloads.height AS file_height, size, ",
            video_columns!(),
            " FROM downloads JOIN videos ON videos.key = video
             LEFT JOIN creators ON creators.key = creator ORDER BY downloads.key DESC"
        );
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map([], |row| {
            let saved = saved(row)?;
            Ok(Download {
                id: DownloadId(row.get("download")?),
                video: read_video(row)?.0,
                at: timestamp(row.get("at")?),
                file: path(row.get("file")?),
                state: match row.get("state")? {
                    WAITING => DownloadState::Waiting,
                    PAUSED => DownloadState::Paused,
                    FAILED => DownloadState::Failed(
                        row.get::<_, Option<String>>("error")?.unwrap_or_default(),
                    ),
                    _ => DownloadState::Done,
                },
                height: row
                    .get::<_, Option<u32>>("file_height")?
                    .or(saved.map(|s| s.height))
                    // The site didn't say it.
                    .filter(|height| *height > 0),
                size: row.get::<_, Option<i64>>("size")?.and_then(|size| size.try_into().ok()),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The finished file of a video, if it was downloaded and is still there.
    pub fn downloaded(&self, video: &SiteVideo) -> Result<Option<PathBuf>> {
        let sql = "SELECT file FROM downloads JOIN videos ON videos.key = video
                   WHERE site = ?1 AND id = ?2 AND state = ?3";
        let state = self.lock();
        let file = state
            .db
            .prepare_cached(sql)?
            .query_row(params![video.site, video.item.id, DONE], |row| row.get(0))
            .optional()?;
        Ok(file.map(path).filter(|file| file.exists()))
    }

    /// Adds a video, or starts it again if it is there and has no finished file.
    pub(crate) fn add_download(
        &self,
        video: &SiteVideo,
        folder: &Path,
        max_height: Option<u32>,
    ) -> Result<DownloadId> {
        self.write(|change, now| {
            let old = match find_video(change, &video.site, &video.item.id)? {
                Some(key) => change
                    .prepare_cached("SELECT key, file, state FROM downloads WHERE video = ?1")?
                    .query_row([key], |row| {
                        Ok((row.get(0)?, path(row.get(1)?), row.get::<_, i64>(2)?))
                    })
                    .optional()?,
                None => None,
            };
            let video_key = put_video(change, video)?;
            if let Some((key, file, state)) = old {
                if state != DONE || !file.exists() {
                    let sql = "UPDATE downloads SET state = ?2, error = NULL, size = NULL,
                               height = NULL WHERE key = ?1";
                    change.execute(sql, [key, WAITING])?;
                }
                return Ok(DownloadId(key));
            }
            let file = free_name(change, folder, &file_name(&video.item.title, &video.item.id))?;
            let sql = "INSERT INTO downloads (video, at, file, max_height)
                       VALUES (?1, ?2, ?3, ?4) RETURNING key";
            let values = params![video_key, now, text(&file)?, max_height];
            Ok(DownloadId(change.query_row(sql, values, |row| row.get(0))?))
        })
    }

    /// Those that have to be done, the oldest first.
    pub(crate) fn jobs(&self) -> Result<Vec<Job>> {
        let sql = "SELECT downloads.key, site, id, file, max_height, saved FROM downloads
                   JOIN videos ON videos.key = video WHERE state = ?1 ORDER BY downloads.key";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map([WAITING], |row| {
            Ok(Job {
                id: DownloadId(row.get(0)?),
                site: row.get(1)?,
                video: row.get(2)?,
                file: path(row.get(3)?),
                max_height: row.get(4)?,
                saved: saved(row)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stops an unfinished download.
    pub(crate) fn pause(&self, id: DownloadId) -> Result<()> {
        self.update(|change| {
            let sql = "UPDATE downloads SET state = ?2 WHERE key = ?1 AND state IN (0, 2)";
            change.execute(sql, [id.0, PAUSED])?;
            Ok(())
        })
    }

    /// Carries on with a download that is paused or has failed.
    pub(crate) fn resume(&self, id: DownloadId) -> Result<()> {
        self.update(|change| {
            let sql = "UPDATE downloads SET state = ?2, error = NULL WHERE key = ?1 AND state < 3";
            change.execute(sql, [id.0, WAITING])?;
            Ok(())
        })
    }

    /// Notes what is there. Returns whether it should still go on.
    pub(crate) fn save_download(&self, id: DownloadId, saved: &Saved) -> Result<bool> {
        let json = serde_json::to_string(saved)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.update(|change| {
            let sql = "UPDATE downloads SET saved = ?2 WHERE key = ?1 AND state = ?3";
            Ok(change.prepare_cached(sql)?.execute(params![id.0, json, WAITING])? > 0)
        })
    }

    pub(crate) fn fail_download(&self, id: DownloadId, error: &str) -> Result<()> {
        self.update(|change| {
            let sql = "UPDATE downloads SET state = ?2, error = ?3 WHERE key = ?1 AND state = ?4";
            change.execute(sql, params![id.0, FAILED, error, WAITING])?;
            Ok(())
        })
    }

    /// Fails if someone removed it in the meantime.
    pub(crate) fn finish_download(&self, id: DownloadId, file: &Path, size: u64) -> Result<bool> {
        let size = i64::try_from(size).unwrap_or(i64::MAX);
        self.update(|change| {
            let sql = "UPDATE downloads SET state = ?2, error = NULL, file = ?3, size = ?4,
                       height = saved ->> '$.height', saved = NULL WHERE key = ?1";
            Ok(change.execute(sql, params![id.0, DONE, text(file)?, size])? > 0)
        })
    }

    /// Forgets a download, and returns its file and whether that is finished.
    pub(crate) fn remove_download(&self, id: DownloadId) -> Result<Option<(PathBuf, bool)>> {
        self.delete(|change| {
            let sql = "DELETE FROM downloads WHERE key = ?1 RETURNING file, state";
            let row = |row: &Row| Ok((path(row.get(0)?), row.get::<_, i64>(1)? == DONE));
            Ok(change.query_row(sql, [id.0], row).optional()?)
        })
    }
}

fn saved(row: &Row) -> rusqlite::Result<Option<Saved>> {
    let json: Option<String> = row.get("saved")?;
    // If it is damaged, the download starts again.
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
}

fn path(text: String) -> PathBuf {
    text.into()
}

fn text(path: &Path) -> Result<&str> {
    let error = || std::io::Error::other("the folder's name is not valid text");
    path.to_str().ok_or_else(|| LibraryError::File(error()))
}

/// A name that works on all systems, without the ending.
fn file_name(title: &str, id: &str) -> String {
    /// Most file systems allow 255 bytes, and unfinished files have longer names.
    const MAX_TITLE: usize = 160;
    let clean = |text: &str| {
        let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
        let text = text.replace(bad, " ");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let title = clean(title);
    let title = &title[..title.floor_char_boundary(MAX_TITLE)];
    // One with a dot at the start would be hidden.
    let title = title.trim_matches(['.', ' ']);
    let id = clean(id);
    let id = &id[..id.floor_char_boundary(40)];
    if title.is_empty() { id.into() } else { format!("{title} [{id}]") }
}

/// A path that nothing uses yet.
fn free_name(change: &Connection, folder: &Path, name: &str) -> Result<PathBuf> {
    let mut query = change.prepare_cached("SELECT 1 FROM downloads WHERE file = ?1")?;
    let mut number = 1;
    loop {
        let file = match number {
            1 => folder.join(format!("{name}.mp4")),
            number => folder.join(format!("{name} ({number}).mp4")),
        };
        if !file.exists() && !query.exists([text(&file)?])? {
            return Ok(file);
        }
        number += 1;
    }
}
