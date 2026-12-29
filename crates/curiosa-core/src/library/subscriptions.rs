use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{
    Cursor, Library, Page, Question, Result, answers, find_creator, millis, put_creator, put_video,
    read_video, timestamp, video_columns,
};
use crate::types::{CreatorItem, Timestamp, VideoItem};
use crate::{SiteCreator, SiteVideo};

const OLD: i64 = 0;
const NEW: i64 = 1;

/// A creator that someone follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Subscription {
    /// Who.
    pub creator: SiteCreator,
    /// How many videos are new.
    pub new: u32,
    /// When we last looked for new videos, if we have.
    pub checked: Option<Timestamp>,
}

/// A video that appeared after someone subscribed to its creator.
#[derive(Clone, Debug, PartialEq)]
pub struct NewVideo {
    /// The video.
    pub video: SiteVideo,
    /// Whether it wasn't opened or marked as seen.
    pub new: bool,
    /// Whether the site no longer has it.
    pub gone: bool,
}

impl Library {
    /// Follows a creator. Only videos that appear after the first check count as new. The site isn't told,
    /// see [`Core::subscribe`](crate::Core::subscribe).
    pub fn subscribe(&self, creator: &SiteCreator) -> Result<()> {
        self.write(|change, now| add(change, creator, now).map(drop))
    }

    /// Follows creators that someone follows on the site too, and returns how many are new.
    pub(crate) fn subscribe_from_account(&self, creators: &[SiteCreator]) -> Result<u32> {
        self.write(|change, now| {
            let mut new = 0;
            for creator in creators {
                new += u32::from(add(change, creator, now)?);
                set_in_feed(change, &creator.site, &creator.item.id)?;
            }
            Ok(new)
        })
    }

    /// Stops following a creator.
    pub fn unsubscribe(&self, site: &str, creator: &str) -> Result<()> {
        self.delete(|change| {
            let sql = "DELETE FROM subscriptions
                       WHERE creator = (SELECT key FROM creators WHERE site = ?1 AND id = ?2)";
            change.execute(sql, [site, creator])?;
            let creator = creator.to_owned();
            let about = [Question::Creator(creator.clone()), Question::CreatorVideos(creator)];
            answers::forget_about(change, site, &about)
        })
    }

    /// Whether someone follows this creator.
    pub fn is_subscribed(&self, site: &str, creator: &str) -> Result<bool> {
        let sql = "SELECT 1 FROM subscriptions JOIN creators ON creators.key = creator
                   WHERE site = ?1 AND id = ?2";
        Ok(self.lock().db.prepare_cached(sql)?.exists([site, creator])?)
    }

    /// Everyone that someone follows, by name. Hidden videos don't count as new.
    pub fn subscriptions(&self) -> Result<Vec<Subscription>> {
        let sql = format!(
            "SELECT followed.site AS site, followed.id AS id, followed.name AS name,
                 followed.avatar AS avatar, checked,
                 (SELECT count(*) FROM subscription_videos JOIN videos ON videos.key = video
                  LEFT JOIN creators ON creators.key = videos.creator
                  WHERE subscription_videos.creator = followed.key AND state = 1{}{}) AS new
             FROM subscriptions JOIN creators AS followed ON followed.key = creator
             ORDER BY lowercase(followed.name), followed.key",
            self.ai_filter(),
            self.ai_creator_filter()
        );
        let state = self.lock();
        let mut query = state.db.prepare_cached(&sql)?;
        let rows = query.query_map([], |row| {
            let checked = row.get::<_, Option<i64>>("checked")?.map(timestamp);
            Ok(Subscription { creator: read_creator(row)?, new: row.get("new")?, checked })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The creator of a site that was not checked for the longest, if that was before this time. There
    /// is another time for those whose videos are in the site's list of new ones.
    pub(crate) fn unchecked(
        &self,
        site: &str,
        before: Timestamp,
        before_in_feed: Timestamp,
    ) -> Result<Option<SiteCreator>> {
        let sql = "SELECT site, id, name, avatar FROM subscriptions
                   JOIN creators ON creators.key = creator
                   WHERE site = ?1 AND (tried IS NULL OR tried > ?4
                       OR tried <= CASE WHEN in_feed THEN ?3 ELSE ?2 END)
                   ORDER BY tried LIMIT 1";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        // The clock can have been wrong.
        let [before, before_in_feed] =
            [before, before_in_feed].map(|time| millis(Duration::from_secs(time)));
        let values = params![site, before, before_in_feed, (state.clock)()];
        Ok(query.query_row(values, read_creator).optional()?)
    }

    /// Remembers that a creator could not be checked, so that others come first.
    pub(crate) fn tried(&self, creator: &SiteCreator) -> Result<()> {
        self.write(|change, now| {
            let sql = "UPDATE subscriptions SET tried = ?3
                       WHERE creator = (SELECT key FROM creators WHERE site = ?1 AND id = ?2)";
            change.prepare_cached(sql)?.execute(params![creator.site, creator.item.id, now])?;
            Ok(())
        })
    }

    /// Takes the first page of a creator's videos, which are sorted by age, and returns how many are
    /// new.
    pub(crate) fn checked(&self, creator: &SiteCreator, videos: &[VideoItem]) -> Result<u32> {
        let hidden = if self.hides_creator(&creator.site, &creator.item) {
            vec![true; videos.len()]
        } else {
            self.hidden(&creator.site, videos)
        };
        self.write(|change, now| {
            let Some(key) = find_creator(change, &creator.site, &creator.item.id)? else {
                return Ok(0);
            };
            let sql = "SELECT checked FROM subscriptions WHERE creator = ?1";
            let checked: Option<Option<i64>> =
                change.prepare_cached(sql)?.query_row([key], |row| row.get(0)).optional()?;
            // Someone unsubscribed in the meantime.
            let Some(checked) = checked else { return Ok(0) };

            let sql = "SELECT 1 FROM subscription_videos JOIN videos ON videos.key = video
                       WHERE subscription_videos.creator = ?1 AND site = ?2 AND id = ?3";
            let mut query = change.prepare_cached(sql)?;
            let known = videos.iter().map(|item| query.exists(params![key, creator.site, item.id]));
            let known = known.collect::<rusqlite::Result<Vec<_>>>()?;
            // What comes after the last one that we know is older. It moves to this page when another
            // is deleted.
            let end = match checked {
                None => 0,
                Some(_) => known.iter().rposition(|known| *known).unwrap_or(videos.len()),
            };
            let (mut new, mut found) = (0, false);
            for (index, (item, known)) in videos.iter().zip(known).enumerate() {
                if known {
                    continue;
                }
                let state = if index < end { NEW } else { OLD };
                found |= state == NEW;
                new += u32::from(state == NEW && !hidden[index]);
                let video = SiteVideo { site: creator.site.clone(), item: item.clone() };
                add_video(change, key, &video, now - index as i64, state)?;
            }
            // The site's list of new videos should have had them first.
            let sql = "UPDATE subscriptions SET checked = ?2, tried = ?2,
                           in_feed = CASE WHEN ?3 THEN 0 ELSE in_feed END
                       WHERE creator = ?1";
            change.prepare_cached(sql)?.execute(params![key, now, found])?;
            Ok(new)
        })
    }

    /// Forgets all videos that were found for the subscriptions of a site.
    pub(crate) fn forget_new_videos(&self, site: &str) -> Result<()> {
        self.write(|change, _| {
            let sql = "DELETE FROM subscription_videos
                       WHERE creator IN (SELECT key FROM creators WHERE site = ?1)";
            change.execute(sql, [site])?;
            Ok(())
        })
    }

    /// When we last tried to read a site's list of new videos, and whether that worked.
    pub(crate) fn feed_tried(&self, site: &str) -> Result<Option<(Timestamp, bool)>> {
        let sql = "SELECT tried, checked IS tried FROM feeds WHERE site = ?1 AND tried <= ?2";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        // The clock can have been wrong.
        let row = query.query_row(params![site, (state.clock)()], |row| {
            Ok((timestamp(row.get(0)?), row.get(1)?))
        });
        Ok(row.optional()?)
    }

    /// Remembers that a site's list of new videos could not be read.
    pub(crate) fn feed_failed(&self, site: &str) -> Result<()> {
        self.write(|change, now| {
            let sql = "INSERT INTO feeds (site, tried) VALUES (?1, ?2)
                       ON CONFLICT DO UPDATE SET tried = ?2";
            change.execute(sql, params![site, now])?;
            Ok(())
        })
    }

    /// Whether these videos, the newest of a site's list, go back to one that we know, so that no page
    /// is missing. The first time, one page is enough.
    pub(crate) fn feed_is_complete(&self, site: &str, videos: &[VideoItem]) -> Result<bool> {
        let state = self.lock();
        Ok(!was_read(&state.db, site)? || known(&state.db, site, videos)?.contains(&true))
    }

    /// Takes a site's list of the new videos of everyone that someone follows there, the newest first,
    /// and returns how many are new. Those of creators that nobody follows here are left out.
    pub(crate) fn feed_read(&self, site: &str, videos: &[VideoItem]) -> Result<u32> {
        let hidden = self.hidden(site, videos);
        self.write(|change, now| {
            let known = known(change, site, videos)?;
            // As for a single creator: what comes after the last one that we know is older.
            let end = match was_read(change, site)? {
                false => 0,
                true => known.iter().rposition(|known| *known).unwrap_or(videos.len()),
            };
            let (mut new, mut others) = (0, 0);
            for (index, item) in videos.iter().enumerate() {
                let sql = "SELECT creators.key, checked IS NOT NULL FROM subscriptions
                           JOIN creators ON creators.key = creator WHERE site = ?1 AND id = ?2";
                let id = item.creator.as_ref().map(|creator| &creator.id);
                let creator: Option<(i64, bool)> = change
                    .prepare_cached(sql)?
                    .query_row(params![site, id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?;
                let (Some((key, checked)), Some(id)) = (creator, id) else {
                    others += 1;
                    continue;
                };
                set_in_feed(change, site, id)?;
                // Only what appears after a creator's first check is new.
                let state = if index < end && checked { NEW } else { OLD };
                let video = SiteVideo { site: site.into(), item: item.clone() };
                let added = add_video(change, key, &video, now - index as i64, state)?;
                if added && state == NEW && !hidden[index] {
                    new += 1;
                }
            }
            log::debug!("{site}: {others} of {} videos are of nobody followed here", videos.len());
            let sql = "INSERT OR REPLACE INTO feeds (site, checked, tried) VALUES (?1, ?2, ?2)";
            change.execute(sql, params![site, now])?;
            Ok(new)
        })
    }

    /// The videos that appeared since someone subscribed, the last one first. Of one creator, with
    /// their site and ID, or of all.
    pub fn new_videos(
        &self,
        creator: Option<(&str, &str)>,
        cursor: Option<Cursor>,
    ) -> Result<Page<NewVideo>> {
        // Two creators can have the same video.
        let sql = format!(
            "SELECT found.rank, found.video, found.state = 1 AS new, {}
             FROM (SELECT video, max(rank) AS rank, min(state) AS state FROM subscription_videos
                   WHERE state > 0 AND (?4 IS NULL OR creator =
                       (SELECT key FROM creators WHERE site = ?4 AND id = ?5)){of_creators}
                   GROUP BY video) AS found
             JOIN videos ON videos.key = found.video
             LEFT JOIN creators ON creators.key = videos.creator
             WHERE (found.rank, found.video) < (?1, ?2){ai}
             ORDER BY found.rank DESC, found.video DESC LIMIT ?3",
            video_columns!(),
            of_creators = self.ai_creator_filter(),
            ai = self.ai_filter()
        );
        let (site, id) = creator.unzip();
        self.page(&sql, cursor, &[&site, &id], |row| {
            let (video, gone) = read_video(row)?;
            Ok(NewVideo { video, new: row.get("new")?, gone })
        })
    }

    /// Marks a video as seen, without opening it.
    pub fn mark_seen(&self, site: &str, id: &str) -> Result<()> {
        self.write(|change, _| see(change, site, id))
    }

    /// Marks all videos as seen. Of one creator, with their site and ID, or of all.
    pub fn mark_all_seen(&self, creator: Option<(&str, &str)>) -> Result<()> {
        self.write(|change, _| {
            let sql = "UPDATE subscription_videos SET state = 2 WHERE state = 1 AND (?1 IS NULL
                       OR creator = (SELECT key FROM creators WHERE site = ?1 AND id = ?2))";
            let (site, id) = creator.unzip();
            change.execute(sql, params![site, id])?;
            Ok(())
        })
    }
}

/// Marks a video as seen.
pub fn see(change: &Connection, site: &str, id: &str) -> Result<()> {
    let sql = "UPDATE subscription_videos SET state = 2 WHERE state = 1
               AND video = (SELECT key FROM videos WHERE site = ?1 AND id = ?2)";
    change.prepare_cached(sql)?.execute([site, id])?;
    Ok(())
}

/// Returns whether the creator didn't have it yet.
fn add_video(
    change: &Connection,
    creator: i64,
    video: &SiteVideo,
    rank: i64,
    state: i64,
) -> Result<bool> {
    let video = put_video(change, video)?;
    let sql = "INSERT INTO subscription_videos (creator, video, rank, state)
               VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING";
    Ok(change.prepare_cached(sql)?.execute([creator, video, rank, state])? > 0)
}

/// Which of these videos some subscription has.
fn known(db: &Connection, site: &str, videos: &[VideoItem]) -> Result<Vec<bool>> {
    let sql = "SELECT 1 FROM subscription_videos JOIN videos ON videos.key = video
               WHERE site = ?1 AND id = ?2";
    let mut query = db.prepare_cached(sql)?;
    let known = videos.iter().map(|item| query.exists([site, &item.id]));
    Ok(known.collect::<rusqlite::Result<_>>()?)
}

/// Whether a site's list of new videos could be read before.
fn was_read(db: &Connection, site: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM feeds WHERE site = ?1 AND checked IS NOT NULL";
    Ok(db.prepare_cached(sql)?.exists([site])?)
}

fn set_in_feed(change: &Connection, site: &str, creator: &str) -> Result<()> {
    let sql = "UPDATE subscriptions SET in_feed = 1
               WHERE creator = (SELECT key FROM creators WHERE site = ?1 AND id = ?2)";
    change.prepare_cached(sql)?.execute([site, creator])?;
    Ok(())
}

/// Returns whether it is a new subscription.
pub fn add(change: &Connection, creator: &SiteCreator, since: i64) -> Result<bool> {
    let creator = put_creator(change, &creator.site, &creator.item)?;
    let sql = "INSERT INTO subscriptions (creator, since) VALUES (?1, ?2) ON CONFLICT DO NOTHING";
    Ok(change.prepare_cached(sql)?.execute([creator, since])? > 0)
}

pub fn read_creator(row: &Row) -> rusqlite::Result<SiteCreator> {
    let item = CreatorItem {
        id: row.get("id")?,
        name: row.get("name")?,
        avatar: row.get("avatar")?,
        ai: false,
    };
    Ok(SiteCreator { site: row.get("site")?, item })
}
