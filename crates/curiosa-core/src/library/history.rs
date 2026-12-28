use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rusqlite::{OptionalExtension, ToSql, params};

use super::{
    Cursor, Library, Page, Question, Result, ai, answers, duration, find_video, millis, put_video,
    read_video, timestamp, video_columns,
};
use crate::SiteVideo;
use crate::types::Timestamp;

/// Someone who only had a look doesn't want to carry on there.
const START: Duration = Duration::from_secs(10);
/// The end is often only credits. This much of it, but at most `MAX_END`.
const END: f64 = 0.05;
const MAX_END: Duration = Duration::from_secs(60);

/// From this part on, a video counts as watched. The same as in Lewdex, which has it from Jellyfin.
const WATCHED: f64 = 0.9;

const BARELY: i64 = 0;
const UNFINISHED: i64 = 1;
const FINISHED: i64 = 2;

/// A video in the history.
#[derive(Clone, Debug, PartialEq)]
pub struct Watched {
    /// What was watched.
    pub video: SiteVideo,
    /// When it was opened last.
    pub at: Timestamp,
    /// How far.
    pub progress: Progress,
    /// Whether the site no longer has it.
    pub gone: bool,
}

/// How far a video was watched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Where it was closed.
    pub position: Duration,
    /// Whether that was at the end.
    pub finished: bool,
}

/// Which videos count as watched. See [`Library::seen`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen(HashMap<String, HashSet<String>>);

impl Seen {
    /// Whether someone watched this video.
    pub fn has(&self, video: &SiteVideo) -> bool {
        self.0.get(&video.site).is_some_and(|ids| ids.contains(&video.item.id))
    }
}

impl Library {
    /// All videos that count as watched, here or on the site, to mark them wherever they appear. Read
    /// it again after changes.
    pub fn seen(&self) -> Result<Seen> {
        let sql = "SELECT site, id FROM history JOIN videos ON videos.key = video WHERE watched
                   UNION SELECT site, id FROM watched_there";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let mut rows = query.query([])?;
        let mut seen = Seen::default();
        while let Some(row) = rows.next()? {
            seen.0.entry(row.get("site")?).or_default().insert(row.get("id")?);
        }
        Ok(seen)
    }

    /// Adds a video that someone opens to the history, and returns where to carry on, if they were in
    /// the middle of it. It is no longer new in the subscriptions.
    ///
    /// Incognito, or if the history is paused, this only returns where to carry on.
    pub fn open_video(&self, video: &SiteVideo) -> Result<Option<Duration>> {
        let paused = self.settings().history_paused;
        let progress = self.progress(&video.site, &video.item.id)?;
        self.unless_incognito(|change, now| {
            if !paused {
                let key = put_video(change, video)?;
                let sql = "INSERT INTO history (video, at) VALUES (?1, ?2)
                           ON CONFLICT (video) DO UPDATE SET at = excluded.at, short = 0";
                change.prepare_cached(sql)?.execute([key, now])?;
            }
            super::subscriptions::see(change, &video.site, &video.item.id)
        })?;
        let position = progress.filter(|progress| !progress.finished);
        Ok(position.map(|progress| progress.position).filter(|position| *position >= START))
    }

    /// Remembers where a video is. Call it every few seconds, and when the video closes.
    ///
    /// Returns whether it counts as watched. That is so once it was at 90% of its length, also after
    /// skipping there, and stays so until it is deleted from the history.
    ///
    /// Does nothing if the video is not in the history, so it stays deleted if someone deletes the
    /// history while it plays.
    pub fn watched_to(
        &self,
        site: &str,
        id: &str,
        position: Duration,
        length: Option<Duration>,
    ) -> Result<bool> {
        if self.settings().history_paused {
            return Ok(false);
        }
        let watched = Self::is_watched_at(position, length);
        let near_end = length.is_some_and(|length| {
            !length.is_zero() && length.saturating_sub(position) <= length.mul_f64(END).min(MAX_END)
        });
        let state = match () {
            () if near_end => FINISHED,
            () if position >= START => UNFINISHED,
            () => BARELY,
        };
        self.unless_incognito(|change, _| {
            let Some(video) = find_video(change, site, id)? else { return Ok(false) };
            let sql = "UPDATE history SET position = ?2, state = ?3, watched = watched OR ?4
                       WHERE video = ?1 RETURNING watched";
            let values = [video, millis(position), state, i64::from(watched)];
            let watched = change.prepare_cached(sql)?.query_row(values, |row| row.get(0));
            let watched = watched.optional()?.unwrap_or(false);
            // Not every site says it in lists.
            let sql = "UPDATE videos SET duration = ?2 WHERE key = ?1 AND duration IS NULL";
            let length = length.and_then(|length| u32::try_from(length.as_secs()).ok());
            change.prepare_cached(sql)?.execute(params![video, length])?;
            Ok(watched)
        })
    }

    /// Adds a short that someone watched to the end. It gets into a part of the history of its own, see
    /// [`shorts_history`](Self::shorts_history), unless it is in the history as an ordinary video.
    ///
    /// Does nothing incognito, or if the history is paused.
    pub fn watched_short(&self, video: &SiteVideo, length: Option<Duration>) -> Result<()> {
        if self.settings().history_paused {
            return Ok(());
        }
        self.unless_incognito(|change, now| {
            let key = put_video(change, video)?;
            let sql = "INSERT INTO history (video, at, position, state, watched, short)
                       VALUES (?1, ?2, ?3, ?4, 1, 1)
                       ON CONFLICT (video) DO UPDATE SET
                           watched = 1, at = iif(short, excluded.at, at)";
            let values = [key, now, millis(length.unwrap_or_default()), FINISHED];
            change.prepare_cached(sql)?.execute(values)?;
            super::subscriptions::see(change, &video.site, &video.item.id)
        })
    }

    /// Whether a position is so far that the video counts as watched.
    pub(crate) fn is_watched_at(position: Duration, length: Option<Duration>) -> bool {
        let known = length.filter(|length| !length.is_zero());
        known.is_some_and(|length| position >= length.mul_f64(WATCHED))
    }

    /// How far a video was watched, if it is in the history.
    pub fn progress(&self, site: &str, id: &str) -> Result<Option<Progress>> {
        let sql = "SELECT position, state FROM history JOIN videos ON videos.key = video
                   WHERE site = ?1 AND id = ?2";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        Ok(query.query_row([site, id], read_progress).optional()?)
    }

    /// The videos that someone opened, the last one first. With words, only the ones that have all of
    /// them in the title or the creator's name. Without [shorts](Self::shorts_history).
    pub fn history(&self, words: &str, cursor: Option<Cursor>) -> Result<Page<Watched>> {
        self.search_history(false, words, cursor)
    }

    /// The same for the shorts that someone watched to the end.
    pub fn shorts_history(&self, words: &str, cursor: Option<Cursor>) -> Result<Page<Watched>> {
        self.search_history(true, words, cursor)
    }

    fn search_history(
        &self,
        shorts: bool,
        words: &str,
        cursor: Option<Cursor>,
    ) -> Result<Page<Watched>> {
        let words = words.to_lowercase();
        let words = serde_json::Value::from_iter(words.split_whitespace()).to_string();
        let filter = "short = ?5 AND NOT EXISTS (SELECT 1 FROM json_each(?4) WHERE
                      instr(lowercase(title || ' ' || coalesce(name, '')), value) = 0)";
        self.watched(filter, &[&words, &shorts], cursor)
    }

    /// The videos to carry on with, the last one first.
    pub fn unfinished(&self, cursor: Option<Cursor>) -> Result<Page<Watched>> {
        self.watched("state = 1 AND NOT gone", &[], cursor)
    }

    /// The part of the history that a condition in SQL chooses.
    fn watched(
        &self,
        filter: &str,
        parameters: &[&dyn ToSql],
        cursor: Option<Cursor>,
    ) -> Result<Page<Watched>> {
        let sql = format!(
            "SELECT at, video, position, state, {} FROM history
             JOIN videos ON videos.key = video LEFT JOIN creators ON creators.key = videos.creator
             WHERE (at, video) < (?1, ?2) AND {filter}{ai}
             ORDER BY at DESC, video DESC LIMIT ?3",
            video_columns!(),
            ai = self.ai_filter()
        );
        self.page(&sql, cursor, parameters, |row| {
            let (video, gone) = read_video(row)?;
            let at = timestamp(row.get("at")?);
            Ok(Watched { video, at, progress: read_progress(row)?, gone })
        })
    }

    /// Deletes one video from the history, and its comments from the answers that were kept.
    pub fn forget(&self, site: &str, id: &str) -> Result<()> {
        self.delete(|change| {
            let sql = "DELETE FROM history
                       WHERE video = (SELECT key FROM videos WHERE site = ?1 AND id = ?2)";
            change.execute(sql, [site, id])?;
            answers::forget_about(change, site, &[Question::Comments(id.into())])
        })
    }

    /// Deletes all shorts from the history.
    pub fn clear_shorts_history(&self) -> Result<()> {
        self.delete(|change| {
            change.execute_batch("DELETE FROM history WHERE short")?;
            Ok(())
        })
    }

    /// Deletes the whole history, also the shorts, and everything that was kept from the answers of sites.
    pub fn clear_history(&self) -> Result<()> {
        self.delete(|change| {
            change.execute_batch("DELETE FROM history")?;
            ai::forget_found(change)?;
            answers::forget_answers(change, None)
        })
    }
}

fn read_progress(row: &rusqlite::Row) -> rusqlite::Result<Progress> {
    let finished = row.get::<_, i64>("state")? == FINISHED;
    Ok(Progress { position: duration(row.get("position")?), finished })
}
