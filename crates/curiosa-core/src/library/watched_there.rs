//! Which videos someone watched on the sites themselves.

use rusqlite::{Connection, OptionalExtension, params};

use super::{Library, Result, timestamp};
use crate::types::{Timestamp, VideoItem};

impl Library {
    /// When we last tried to read a site's own history.
    pub(crate) fn watched_there_tried(&self, site: &str) -> Result<Option<Timestamp>> {
        // The clock can have been wrong.
        let sql = "SELECT tried FROM watched_there_tried WHERE site = ?1 AND tried <= ?2";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let tried = query.query_row(params![site, (state.clock)()], |row| row.get(0));
        Ok(tried.optional()?.map(timestamp))
    }

    /// Remembers that a site's own history could not be read.
    pub(crate) fn watched_there_failed(&self, site: &str) -> Result<()> {
        self.write(|change, now| tried(change, site, now))
    }

    /// Whether we know this video and its title from a site's own history already.
    pub(crate) fn knows_watched_there(&self, site: &str, id: &str) -> Result<bool> {
        let sql = "SELECT 1 FROM watched_there WHERE site = ?1 AND id = ?2 AND title IS NOT NULL";
        Ok(self.lock().db.prepare_cached(sql)?.exists([site, id])?)
    }

    /// Adds what is in a site's own history, and returns how many we didn't know.
    ///
    /// Only call it once there is no gap to what we know already, because the next time stops there.
    pub(crate) fn watched_there(&self, site: &str, videos: &[VideoItem]) -> Result<u32> {
        self.write(|change, now| {
            let mut new = 0;
            for item in videos {
                let known = "SELECT 1 FROM watched_there WHERE site = ?1 AND id = ?2";
                new += u32::from(!change.prepare_cached(known)?.exists([site, &item.id])?);
                let sql = "INSERT OR REPLACE INTO watched_there (site, id, title, creator)
                           VALUES (?1, ?2, ?3, ?4)";
                let creator = item.creator.as_ref().map(|creator| &creator.name);
                change.prepare_cached(sql)?.execute(params![site, item.id, item.title, creator])?;
            }
            tried(change, site, now)?;
            Ok(new)
        })
    }
}

fn tried(change: &Connection, site: &str, now: i64) -> Result<()> {
    let sql = "INSERT OR REPLACE INTO watched_there_tried (site, tried) VALUES (?1, ?2)";
    change.execute(sql, params![site, now])?;
    Ok(())
}

/// For when someone logs out, or logs in to another account.
pub fn forget(change: &Connection, site: &str) -> Result<()> {
    change.execute("DELETE FROM watched_there WHERE site = ?1", [site])?;
    change.execute("DELETE FROM watched_there_tried WHERE site = ?1", [site])?;
    // This is from the account too.
    let sql = "DELETE FROM favourites WHERE video IN (SELECT key FROM videos WHERE site = ?1)";
    change.execute(sql, [site])?;
    Ok(())
}
