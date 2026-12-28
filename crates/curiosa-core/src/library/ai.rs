//! Which videos and creators were made with AI, to hide them.
//!
//! Only what a site says and what someone marked counts. Titles and names say too little.

use rusqlite::{Connection, OptionalExtension, params};

use super::{Library, PlaylistId, Result, timestamp};
use crate::types::{CreatorItem, Timestamp, VideoItem};
use crate::{SiteCreator, SiteVideo};

/// A list of the library that can hide videos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HidingList {
    /// See [`Library::history`].
    History,
    /// See [`Library::shorts_history`].
    ShortsHistory,
    /// See [`Library::new_videos`].
    NewVideos,
    /// See [`Library::playlist`].
    Playlist(PlaylistId),
}

const VIDEO: bool = false;
const CREATOR: bool = true;

/// What the library knows about a video or a creator.
#[derive(Clone, Copy, Default)]
struct Mark {
    found: bool,
    by_hand: Option<bool>,
}

/// A condition in SQL that leaves out videos that were made with AI, to put behind a `WHERE` or `ON`. The
/// tables are `videos` and `creators`. It says the same as [`Library::is_ai`].
const NOT_AI: &str = " AND NOT coalesce(
    (SELECT by_hand FROM ai_marks
     WHERE site = videos.site AND of_creator = 0 AND id = videos.id),
    EXISTS (SELECT 1 FROM ai_marks
            WHERE site = videos.site AND of_creator = 0 AND id = videos.id AND found)
    OR EXISTS (SELECT 1 FROM ai_marks
               WHERE site = videos.site AND of_creator = 1 AND id = creators.id
               AND coalesce(by_hand, found)))";

/// The same for the rows of `subscription_videos`, by the creator that someone follows. Not every site
/// says at a video whose it is.
const CREATOR_NOT_AI: &str = " AND subscription_videos.creator NOT IN (
    SELECT ai.key FROM ai_marks JOIN creators AS ai ON ai.site = ai_marks.site AND ai.id = ai_marks.id
    WHERE of_creator = 1 AND coalesce(by_hand, found))";

impl Library {
    /// Whether a video was made with AI: what someone [marked](Self::mark_ai) counts most, then what
    /// the site says about the video or its creator.
    pub fn is_ai(&self, video: &SiteVideo) -> bool {
        let SiteVideo { site, item } = video;
        let mark = self.mark(site, VIDEO, &item.id);
        mark.by_hand.unwrap_or_else(|| {
            let of_creator = |creator| self.is_ai_creator(site, creator);
            mark.found || item.ai || item.creator.as_ref().is_some_and(of_creator)
        })
    }

    /// Whether everything of a creator counts as made with AI. Never only because of one video.
    pub fn is_ai_creator(&self, site: &str, creator: &CreatorItem) -> bool {
        let mark = self.mark(site, CREATOR, &creator.id);
        mark.by_hand.unwrap_or(mark.found || creator.ai)
    }

    /// Whether to leave a video out of lists, because it was made with AI and someone doesn't want to
    /// see that. The lists of the library do this by themselves, and so does a [`Feed`](crate::Feed).
    pub fn hides(&self, video: &SiteVideo) -> bool {
        self.settings().hide_ai && self.is_ai(video)
    }

    /// Whether to show none of a creator's videos.
    pub fn hides_creator(&self, site: &str, creator: &CreatorItem) -> bool {
        self.settings().hide_ai && self.is_ai_creator(site, creator)
    }

    /// How many videos a list of the library leaves out.
    pub fn hidden_in(&self, list: HidingList) -> Result<u32> {
        if !self.settings().hide_ai {
            return Ok(0);
        }
        let (rows, playlist) = match list {
            HidingList::History => {
                ("SELECT video FROM history WHERE NOT short AND ?1 IS NULL", None)
            }
            HidingList::ShortsHistory => {
                ("SELECT video FROM history WHERE short AND ?1 IS NULL", None)
            }
            HidingList::NewVideos => {
                ("SELECT video FROM subscription_videos WHERE state > 0 AND ?1 IS NULL", None)
            }
            HidingList::Playlist(id) => {
                ("SELECT video FROM playlist_videos WHERE playlist = ?1", Some(id.0))
            }
        };
        let of_creators = if list == HidingList::NewVideos { CREATOR_NOT_AI } else { "" };
        let sql = format!(
            "SELECT (SELECT count(DISTINCT video) FROM ({rows})) - count(*) FROM videos
             LEFT JOIN creators ON creators.key = videos.creator
             WHERE videos.key IN ({rows}{of_creators}){NOT_AI}"
        );
        let state = self.lock();
        let mut query = state.db.prepare_cached(&sql)?;
        Ok(query.query_row([playlist], |row| row.get(0))?)
    }

    /// Which of these videos to hide.
    pub(super) fn hidden(&self, site: &str, items: &[VideoItem]) -> Vec<bool> {
        let hides =
            |item: &VideoItem| self.hides(&SiteVideo { site: site.into(), item: item.clone() });
        items.iter().map(hides).collect()
    }

    /// Remembers that someone says that a video was made with AI, or that it wasn't.
    pub fn mark_ai(&self, video: &SiteVideo, ai: bool) -> Result<()> {
        self.write(|change, _| mark_by_hand(change, &video.site, VIDEO, &video.item.id, ai))
    }

    /// The same for everything of a creator. A video that was marked itself stays as it is.
    pub fn mark_ai_creator(&self, creator: &SiteCreator, ai: bool) -> Result<()> {
        self.write(|change, _| mark_by_hand(change, &creator.site, CREATOR, &creator.item.id, ai))
    }

    /// Forgets everything that someone marked.
    pub fn clear_ai_marks(&self) -> Result<()> {
        self.delete(|change| {
            change.execute_batch(
                "UPDATE ai_marks SET by_hand = NULL;
                 DELETE FROM ai_marks WHERE NOT found;",
            )?;
            Ok(())
        })
    }

    /// Remembers the videos and creators of a list that the site says were made with AI. That a list
    /// says nothing means nothing. Returns how many videos are newly known.
    pub(crate) fn found_ai<'a>(
        &self,
        site: &str,
        items: impl IntoIterator<Item = &'a VideoItem>,
    ) -> Result<u32> {
        let items: Vec<_> = items.into_iter().filter(|item| says_ai(item)).collect();
        if items.is_empty() {
            return Ok(0);
        }
        self.unless_incognito(|change, _| {
            let mut new = 0;
            for item in items {
                if item.ai {
                    new += u32::from(mark_found(change, site, VIDEO, &item.id)?);
                }
                if let Some(creator) = item.creator.as_ref().filter(|creator| creator.ai) {
                    mark_found(change, site, CREATOR, &creator.id)?;
                }
            }
            Ok(new)
        })
    }

    /// Remembers what the page of a video says, which is more than lists do: without a mark on it, the
    /// video isn't in the site's category any more.
    pub(crate) fn found_ai_on_page(&self, site: &str, id: &str, item: &VideoItem) -> Result<()> {
        // The site can know it by several IDs.
        let item = VideoItem { id: id.into(), ..item.clone() };
        self.found_ai(site, [&item])?;
        if item.ai || !self.mark(site, VIDEO, id).found {
            return Ok(());
        }
        self.unless_incognito(|change, _| {
            let sql = "UPDATE ai_marks SET found = 0
                       WHERE site = ?1 AND of_creator = 0 AND id = ?2";
            change.execute(sql, [site, id])?;
            Ok(())
        })
    }

    /// Remembers what a creator's own page says. Not every page says it, so no mark means nothing.
    pub(crate) fn found_ai_creator(&self, site: &str, creator: &CreatorItem) -> Result<()> {
        if !creator.ai {
            return Ok(());
        }
        self.unless_incognito(|change, _| mark_found(change, site, CREATOR, &creator.id).map(drop))
    }

    /// Whether the site already said this about a video.
    pub(crate) fn knows_ai(&self, site: &str, id: &str) -> bool {
        self.mark(site, VIDEO, id).found
    }

    /// When we last tried to read a site's list of such videos, and whether that ever worked.
    pub(crate) fn ai_list_tried(&self, site: &str) -> Result<Option<(Timestamp, bool)>> {
        // The clock can have been wrong.
        let sql = "SELECT tried, worked FROM ai_lists WHERE site = ?1 AND tried <= ?2";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let row = query.query_row(params![site, (state.clock)()], |row| {
            Ok((timestamp(row.get(0)?), row.get(1)?))
        });
        Ok(row.optional()?)
    }

    /// Remembers that we tried to read that list.
    pub(crate) fn tried_ai_list(&self, site: &str, worked: bool) -> Result<()> {
        self.write(|change, now| {
            let sql = "INSERT INTO ai_lists (site, tried, worked) VALUES (?1, ?2, ?3)
                       ON CONFLICT DO UPDATE SET tried = ?2, worked = worked OR ?3";
            change.execute(sql, params![site, now, worked])?;
            Ok(())
        })
    }

    /// What to put into the SQL of a list to hide what someone doesn't want to see.
    pub(super) fn ai_filter(&self) -> &'static str {
        if self.settings().hide_ai { NOT_AI } else { "" }
    }

    /// The same for `subscription_videos`.
    pub(super) fn ai_creator_filter(&self) -> &'static str {
        if self.settings().hide_ai { CREATOR_NOT_AI } else { "" }
    }

    fn mark(&self, site: &str, of_creator: bool, id: &str) -> Mark {
        let sql = "SELECT found, by_hand FROM ai_marks
                   WHERE site = ?1 AND of_creator = ?2 AND id = ?3";
        let state = self.lock();
        let read = || {
            let mut query = state.db.prepare_cached(sql)?;
            let row = query.query_row(params![site, of_creator, id], |row| {
                Ok(Mark { found: row.get(0)?, by_hand: row.get(1)? })
            });
            row.optional()
        };
        // Then what the site says now still counts.
        read()
            .unwrap_or_else(|error| {
                log::warn!("could not read what was made with AI: {error}");
                None
            })
            .unwrap_or_default()
    }
}

fn says_ai(item: &VideoItem) -> bool {
    item.ai || item.creator.as_ref().is_some_and(|creator| creator.ai)
}

/// Returns whether it was not known.
fn mark_found(change: &Connection, site: &str, of_creator: bool, id: &str) -> Result<bool> {
    let sql = "INSERT INTO ai_marks (site, of_creator, id, found) VALUES (?1, ?2, ?3, 1)
               ON CONFLICT DO UPDATE SET found = 1 WHERE NOT found";
    Ok(change.prepare_cached(sql)?.execute(params![site, of_creator, id])? > 0)
}

pub fn mark_by_hand(
    change: &Connection,
    site: &str,
    of_creator: bool,
    id: &str,
    ai: bool,
) -> Result<()> {
    let sql = "INSERT INTO ai_marks (site, of_creator, id, by_hand) VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT DO UPDATE SET by_hand = ?4";
    change.prepare_cached(sql)?.execute(params![site, of_creator, id, ai])?;
    Ok(())
}

/// Forgets what the sites said, which also tells what someone looked at. Their lists are read again.
pub fn forget_found(change: &Connection) -> Result<()> {
    change.execute_batch(
        "DELETE FROM ai_marks WHERE by_hand IS NULL;
         UPDATE ai_marks SET found = 0;
         DELETE FROM ai_lists;",
    )?;
    Ok(())
}
