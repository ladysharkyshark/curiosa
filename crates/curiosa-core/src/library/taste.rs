//! What someone likes, and the videos that can be recommended to them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};

use super::{Library, Result, find_video, millis, put_video, read_video, video_columns};
use crate::recommend::{Candidate, Recommendations, Signal};
use crate::types::{Video, VideoItem};
use crate::{SiteVideo, recommend};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// A signal of this age counts half.
const HALF_LIFE: Duration = DAY.saturating_mul(120);
/// Most lists of a site are different by then, and the addresses of pictures have expired.
const LONGEST: Duration = DAY.saturating_mul(30);
/// Of each site. One has about 500 bytes, and a picture more.
const MOST: u32 = 5000;

/// How much someone likes a video that they did this with.
const FAVOURITE: f64 = 1.0;
const IN_PLAYLIST: f64 = 1.0;
const DOWNLOADED: f64 = 0.75;
const WATCHED: f64 = 0.5;
const WATCHED_THERE: f64 = 0.25;
const NOT_INTERESTED: f64 = -1.5;
/// How much they like the videos of someone they follow.
const FOLLOWED: f64 = 1.0;
/// Followed creators together count at most this much of everything else, once there is enough of it.
const MOST_FOLLOWED: f64 = 0.5;
/// How many videos are compared, those that count most first.
const MOST_SIGNALS: usize = 600;

impl Library {
    /// Remembers what the page of a video said, if the video is in the library and the history isn't
    /// paused. The related videos can be recommended.
    pub(crate) fn learn(&self, site: &str, id: &str, video: &Video) -> Result<()> {
        if self.settings().history_paused {
            return Ok(());
        }
        self.unless_incognito(|change, now| {
            let Some(key) = find_video(change, site, id)? else { return Ok(()) };
            learn_page(change, key, video)?;
            for item in &video.related {
                let candidate = put_candidate(change, site, item, false, now)?;
                let sql = "INSERT INTO related (candidate, video) VALUES (?1, ?2)
                           ON CONFLICT DO NOTHING";
                change.prepare_cached(sql)?.execute([candidate, key])?;
            }
            delete_old_candidates(change, site, now)
        })
    }

    /// Remembers the videos of a list, so that they can be recommended. `everyone` says whether the list
    /// is the same for everyone.
    pub(crate) fn collect(&self, site: &str, items: &[VideoItem], everyone: bool) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        self.unless_incognito(|change, now| {
            for item in items {
                put_candidate(change, site, item, everyone, now)?;
            }
            delete_old_candidates(change, site, now)
        })
    }

    /// Remembers what someone saved on a site.
    pub(crate) fn found_favourites(&self, site: &str, items: &[VideoItem]) -> Result<()> {
        self.unless_incognito(|change, now| {
            for item in items {
                let video = SiteVideo { site: site.into(), item: item.clone() };
                let key = put_video(change, &video)?;
                let sql =
                    "INSERT INTO favourites (video, at) VALUES (?1, ?2) ON CONFLICT DO NOTHING";
                change.prepare_cached(sql)?.execute([key, now])?;
            }
            Ok(())
        })
    }

    /// Remembers that someone saved a video of the library on its site, or removed it there.
    pub(crate) fn set_favourite(&self, site: &str, id: &str, favourite: bool) -> Result<()> {
        if favourite {
            return self.unless_incognito(|change, now| {
                let sql = "INSERT INTO favourites (video, at)
                           SELECT key, ?3 FROM videos WHERE site = ?1 AND id = ?2
                           ON CONFLICT DO NOTHING";
                change.execute(sql, params![site, id, now])?;
                Ok(())
            });
        }
        self.delete(|change| {
            let sql = "DELETE FROM favourites
                       WHERE video = (SELECT key FROM videos WHERE site = ?1 AND id = ?2)";
            change.execute(sql, [site, id])?;
            Ok(())
        })
    }

    /// Never recommends this video again, and less that is like it. Or takes that back.
    pub fn not_interested(&self, video: &SiteVideo, not: bool) -> Result<()> {
        if !not {
            return self.delete(|change| {
                let sql = "DELETE FROM not_interested
                           WHERE video = (SELECT key FROM videos WHERE site = ?1 AND id = ?2)";
                change.execute(sql, [&video.site, &video.item.id])?;
                Ok(())
            });
        }
        self.write(|change, now| {
            let key = put_video(change, video)?;
            let sql = "INSERT OR REPLACE INTO not_interested (video, at) VALUES (?1, ?2)";
            change.execute(sql, [key, now])?;
            Ok(())
        })
    }

    /// How many videos someone [isn't interested](Self::not_interested) in.
    pub fn not_interested_count(&self) -> Result<u32> {
        let sql = "SELECT count(*) FROM not_interested";
        Ok(self.lock().db.query_row(sql, [], |row| row.get(0))?)
    }

    /// Forgets all videos that someone [isn't interested](Self::not_interested) in.
    pub fn clear_not_interested(&self) -> Result<()> {
        self.forget_recommendations();
        self.delete(|change| {
            change.execute("DELETE FROM not_interested", [])?;
            Ok(())
        })
    }

    /// Remembers that a recommended video was visible.
    pub(crate) fn recommendation_shown(&self, video: &SiteVideo) -> Result<()> {
        self.unless_incognito(|change, _| {
            let sql = "UPDATE candidates SET shown = shown + 1 WHERE site = ?1 AND id = ?2";
            change.prepare_cached(sql)?.execute([&video.site, &video.item.id])?;
            Ok(())
        })
    }

    /// Whether there are no videos of a list that is the same for everyone from the last day.
    pub(crate) fn needs_candidates(&self, site: &str) -> Result<bool> {
        let sql =
            "SELECT 1 FROM candidates WHERE site = ?1 AND everyone AND seen > ?2 AND seen <= ?3";
        let state = self.lock();
        let now = (state.clock)();
        let known = state.db.prepare_cached(sql)?.exists(params![site, now - millis(DAY), now])?;
        Ok(!known)
    }

    /// The list that was made last, if it is from the last day and for the same sites.
    pub(crate) fn last_recommendations(&self, sites: &[String]) -> Result<Option<Recommendations>> {
        let state = self.lock();
        let Some(mut last) = state.recommended.clone() else { return Ok(None) };
        let age = (state.clock)() - millis(Duration::from_secs(last.made));
        if last.sites != sites || !(0..=millis(DAY)).contains(&age) {
            return Ok(None);
        }
        let sql = "SELECT 1 FROM not_interested JOIN videos ON videos.key = video
                   WHERE site = ?1 AND id = ?2";
        let mut not_interested = state.db.prepare_cached(sql)?;
        let mut videos = Vec::new();
        for entry in last.videos {
            if !not_interested.exists([&entry.video.site, &entry.video.item.id])? {
                videos.push(entry);
            }
        }
        last.videos = videos;
        Ok(Some(last))
    }

    /// Keeps a list as the [last one](Self::last_recommendations), until the app closes.
    pub(crate) fn keep_recommendations(&self, list: &Recommendations) {
        self.lock().recommended = Some(list.clone());
    }

    /// Makes the next list from what is known then.
    pub(crate) fn forget_recommendations(&self) {
        self.lock().recommended = None;
    }

    /// Makes a list for someone from the videos of these sites. This takes some tenths of a second.
    pub(crate) fn recommend(&self, sites: &[String]) -> Result<Recommendations> {
        let (signals, candidates) = (self.signals()?, self.candidates(sites)?);
        let made = self.now();
        let mut list = recommend::recommend(&signals, candidates, made);
        (list.made, list.sites) = (made, sites.to_vec());
        Ok(list)
    }

    /// What someone likes and doesn't like, without videos that are hidden.
    pub(crate) fn signals(&self) -> Result<Vec<Signal>> {
        let ai = self.ai_filter();
        let state = self.lock();
        let now = (state.clock)();
        let faded = |weight: f64, at: Option<i64>| {
            let age = at.map_or(0, |at| (now - at).max(0));
            weight * 0.5_f64.powf(age as f64 / millis(HALF_LIFE) as f64)
        };

        // The first one is as much as watching long enough, or half of a short video.
        let sql = "SELECT video, ?1 * min(1.0, played * 1.0
                              / max(1, min(300000, coalesce(duration * 500, 300000)))) AS weight, at
                       FROM history JOIN videos ON videos.key = video
                   UNION ALL SELECT video, ?2, at FROM favourites
                   UNION ALL SELECT DISTINCT video, ?3, NULL FROM playlist_videos WHERE playlist != 1
                   UNION ALL SELECT video, ?4, at FROM downloads
                   UNION ALL SELECT video, ?5, at FROM not_interested";
        let values = params![WATCHED, FAVOURITE, IN_PLAYLIST, DOWNLOADED, NOT_INTERESTED];
        let mut weights: HashMap<i64, f64> = HashMap::new();
        let mut query = state.db.prepare_cached(sql)?;
        let mut rows = query.query(values)?;
        while let Some(row) = rows.next()? {
            *weights.entry(row.get(0)?).or_default() += faded(row.get(1)?, row.get(2)?);
        }
        let mut weights: Vec<_> =
            weights.into_iter().filter(|(_, weight)| *weight != 0.0).collect();
        weights.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(b.0.cmp(&a.0)));
        weights.truncate(MOST_SIGNALS);

        let sql = format!(
            "SELECT {} FROM videos LEFT JOIN creators ON creators.key = videos.creator
             WHERE videos.key = ?1{ai}",
            video_columns!()
        );
        let mut video = state.db.prepare_cached(&sql)?;
        let mut tags = state.db.prepare_cached("SELECT tag FROM tags WHERE video = ?1")?;
        let mut names = state.db.prepare_cached("SELECT name FROM performers WHERE video = ?1")?;
        let mut signals = Vec::new();
        for (key, weight) in weights {
            let found = video.query_row([key], |row| Ok(read_video(row)?.0)).optional()?;
            let Some(found) = found else { continue };
            let mut creators = names
                .query_map([key], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            creators.extend(found.item.creator.as_ref().map(|creator| creator.name.clone()));
            signals.push(Signal {
                key: Some(key),
                site: found.site,
                id: found.item.id,
                title: found.item.title,
                tags: tags.query_map([key], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?,
                creators,
                weight,
            });
        }

        let sql = "SELECT site, id, title, creator FROM watched_there WHERE title IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM videos JOIN history ON video = videos.key
                                   WHERE videos.site = watched_there.site AND videos.id = watched_there.id)
                   AND NOT EXISTS (SELECT 1 FROM ai_marks WHERE ai_marks.site = watched_there.site
                                   AND NOT of_creator AND ai_marks.id = watched_there.id
                                   AND coalesce(by_hand, found) AND ?1)
                   LIMIT ?2";
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map(params![!ai.is_empty(), MOST_SIGNALS as i64], |row| {
            Ok(Signal {
                key: None,
                site: row.get(0)?,
                id: row.get(1)?,
                title: row.get(2)?,
                tags: vec![],
                creators: row.get::<_, Option<String>>(3)?.into_iter().collect(),
                weight: WATCHED_THERE,
            })
        })?;
        signals.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);

        let others: f64 = signals.iter().map(|signal| signal.weight.max(0.0)).sum();
        let sql = "SELECT site, name FROM subscriptions JOIN creators ON creators.key = creator";
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let followed = rows.collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        let all = FOLLOWED * followed.len() as f64;
        let enough = signals.len() >= recommend::FEW;
        let scale = if enough { (MOST_FOLLOWED * others / all.max(1.0)).min(1.0) } else { 1.0 };
        signals.extend(followed.into_iter().map(|(site, name)| Signal {
            key: None,
            site,
            id: String::new(),
            title: String::new(),
            tags: vec![],
            creators: vec![name],
            weight: FOLLOWED * scale,
        }));
        Ok(signals)
    }

    /// The videos of these sites that can be recommended.
    pub(crate) fn candidates(&self, sites: &[String]) -> Result<Vec<Candidate>> {
        let mut candidates = Vec::new();
        {
            let state = self.lock();
            let now = (state.clock)();
            let mut related: HashMap<i64, Vec<i64>> = HashMap::new();
            let mut query = state.db.prepare_cached("SELECT candidate, video FROM related")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                related.entry(row.get(0)?).or_default().push(row.get(1)?);
            }
            // What is new from someone they follow is in the subscriptions.
            let sql =
                "SELECT candidates.key, candidates.site, item, everyone, shown, videos.key AS video
                       FROM candidates LEFT JOIN videos USING (site, id)
                       WHERE seen > ?1
                           AND NOT EXISTS (SELECT 1 FROM not_interested WHERE video = videos.key)
                           AND NOT EXISTS (SELECT 1 FROM subscription_videos
                                           WHERE video = videos.key AND state = 1)";
            let mut query = state.db.prepare_cached(sql)?;
            let mut rows = query.query([now - millis(LONGEST)])?;
            while let Some(row) = rows.next()? {
                let site: String = row.get("site")?;
                // One from another version of the app can look different.
                let item = serde_json::from_str(&row.get::<_, String>("item")?);
                let (true, Ok(item)) = (sites.contains(&site), item) else { continue };
                candidates.push(Candidate {
                    video: Arc::new(SiteVideo { site, item }),
                    key: row.get("video")?,
                    related: related.remove(&row.get("key")?).unwrap_or_default(),
                    everyone: row.get("everyone")?,
                    known: false,
                    shown: row.get("shown")?,
                });
            }
        }
        let seen = self.seen()?;
        let favourites = self.favourite_keys()?;
        candidates.retain(|candidate| !self.hides(&candidate.video));
        for candidate in &mut candidates {
            candidate.known = seen.has(&candidate.video)
                || candidate.key.is_some_and(|key| favourites.contains(&key));
        }
        Ok(candidates)
    }

    fn favourite_keys(&self) -> Result<HashSet<i64>> {
        let state = self.lock();
        let mut query = state.db.prepare_cached("SELECT video FROM favourites")?;
        let keys = query.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(keys)
    }

    /// Keeps the picture of a video that can be recommended, if the last list has it.
    pub(super) fn save_candidate_picture(
        &self,
        site: &str,
        id: &str,
        picture: &[u8],
    ) -> Result<()> {
        let is_recommended = self.lock().recommended.as_ref().is_some_and(|list| {
            list.videos.iter().any(|entry| entry.video.site == site && entry.video.item.id == id)
        });
        if !is_recommended {
            return Ok(());
        }
        self.unless_incognito(|change, _| {
            let sql = "UPDATE candidates SET picture = ?3 WHERE site = ?1 AND id = ?2";
            change.prepare_cached(sql)?.execute(params![site, id, picture])?;
            Ok(())
        })
    }

    /// Stops recommending a video whose picture was refused, unless a list had it in the last day. Then
    /// the address can't have expired, and something else is wrong.
    pub(crate) fn picture_expired(&self, site: &str, id: &str) -> Result<()> {
        let yesterday = (self.lock().clock)() - millis(DAY);
        self.update(|change| {
            let sql = "DELETE FROM candidates WHERE site = ?1 AND id = ?2 AND seen <= ?3";
            change.execute(sql, params![site, id, yesterday])?;
            Ok(())
        })
    }
}

/// The picture of a video that can be recommended, if it was kept.
pub fn picture(db: &Connection, site: &str, id: &str) -> Result<Option<Vec<u8>>> {
    let mut query =
        db.prepare_cached("SELECT picture FROM candidates WHERE site = ?1 AND id = ?2")?;
    Ok(query.query_row([site, id], |row| row.get(0)).optional()?.flatten())
}

/// The same with the page itself.
pub fn learn_page(change: &Connection, key: i64, video: &Video) -> Result<()> {
    let performers: Vec<_> = video.performers.iter().map(|who| who.name.clone()).collect();
    learn(change, key, &video.tags, &performers)
}

/// Replaces what is known from the page of a video.
pub fn learn(change: &Connection, key: i64, tags: &[String], performers: &[String]) -> Result<()> {
    change.prepare_cached("DELETE FROM tags WHERE video = ?1")?.execute([key])?;
    change.prepare_cached("DELETE FROM performers WHERE video = ?1")?.execute([key])?;
    for tag in tags {
        let sql = "INSERT INTO tags (video, tag) VALUES (?1, ?2) ON CONFLICT DO NOTHING";
        change.prepare_cached(sql)?.execute(params![key, tag])?;
    }
    for name in performers {
        let sql = "INSERT INTO performers (video, name) VALUES (?1, ?2) ON CONFLICT DO NOTHING";
        change.prepare_cached(sql)?.execute(params![key, name])?;
    }
    Ok(())
}

fn put_candidate(
    change: &Connection,
    site: &str,
    item: &VideoItem,
    everyone: bool,
    now: i64,
) -> Result<i64> {
    // What the site's history says belongs to an account.
    let item = VideoItem { watched: None, ..item.clone() };
    let json = serde_json::to_string(&item)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let sql = "INSERT INTO candidates (site, id, item, seen, everyone) VALUES (?1, ?2, ?3, ?4, ?5)
               ON CONFLICT (site, id) DO UPDATE SET
                   item = excluded.item, seen = excluded.seen, everyone = everyone OR excluded.everyone
               RETURNING key";
    let values = params![site, item.id, json, now, everyone];
    Ok(change.prepare_cached(sql)?.query_row(values, |row| row.get(0))?)
}

fn delete_old_candidates(change: &Connection, site: &str, now: i64) -> Result<()> {
    let sql = "DELETE FROM candidates WHERE seen <= ?1 OR seen > ?2";
    change.prepare_cached(sql)?.execute([now - millis(LONGEST), now])?;
    let sql = "DELETE FROM candidates WHERE key IN (
                   SELECT key FROM candidates WHERE site = ?1 ORDER BY seen DESC, key DESC
                   LIMIT -1 OFFSET ?2)";
    change.prepare_cached(sql)?.execute(params![site, MOST])?;
    Ok(())
}
