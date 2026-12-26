//! Sites that refused our requests, so that they are left alone after a restart too.

use std::time::Duration;

use rusqlite::{OptionalExtension, params};

use super::{Library, Result, millis, timestamp};
use crate::types::Timestamp;

const FIRST_BREAK: Duration = Duration::from_secs(60 * 60);
const LONGEST_BREAK: Duration = Duration::from_secs(24 * 60 * 60);

impl Library {
    /// Starts a break for a site, which gets longer each time. Does nothing during one, because what
    /// someone opens by hand goes on.
    pub(crate) fn refused(&self, site: &str) -> Result<()> {
        if self.break_until(site)?.is_some() {
            return Ok(());
        }
        self.unless_incognito(|change, now| {
            let sql = "SELECT count FROM refusals WHERE site = ?1";
            let count: Option<u32> = change.query_row(sql, [site], |row| row.get(0)).optional()?;
            let count = count.unwrap_or(0);
            let wait = FIRST_BREAK.saturating_mul(1 << count.min(10)).min(LONGEST_BREAK);
            let sql = "INSERT OR REPLACE INTO refusals (site, until, count) VALUES (?1, ?2, ?3)";
            change.execute(sql, params![site, now + millis(wait), count.saturating_add(1)])?;
            Ok(())
        })
    }

    /// The site answers again.
    pub(crate) fn accepted(&self, site: &str) -> Result<()> {
        self.delete(|change| {
            change.prepare_cached("DELETE FROM refusals WHERE site = ?1")?.execute([site])?;
            Ok(())
        })
    }

    /// Until when Curiosa asks a site for nothing by itself, because the site refused something.
    /// `None` if there is no such break.
    pub fn break_until(&self, site: &str) -> Result<Option<Timestamp>> {
        // The clock can have been wrong.
        let sql = "SELECT until FROM refusals WHERE site = ?1 AND until > ?2 AND until <= ?3";
        let state = self.lock();
        let now = (state.clock)();
        let values = params![site, now, now + millis(LONGEST_BREAK)];
        let until = state.db.prepare_cached(sql)?.query_row(values, |row| row.get(0)).optional()?;
        Ok(until.map(timestamp))
    }
}
