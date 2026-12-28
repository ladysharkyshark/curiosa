use rusqlite::{Connection, Row, params};

use super::{Library, Result};
use crate::SiteNiche;
use crate::types::Niche;

impl Library {
    /// Follows a niche, so that [`Shorts`](crate::Shorts) has videos of it.
    pub fn follow_niche(&self, niche: &SiteNiche) -> Result<()> {
        self.write(|change, now| add(change, niche, now).map(drop))
    }

    /// Follows niches that someone follows on the site too, and returns how many are new.
    pub(crate) fn follow_from_account(&self, niches: &[SiteNiche]) -> Result<u32> {
        self.write(|change, now| {
            let mut new = 0;
            for niche in niches {
                new += u32::from(add(change, niche, now)?);
            }
            Ok(new)
        })
    }

    /// Stops following a niche.
    pub fn unfollow_niche(&self, site: &str, id: &str) -> Result<()> {
        self.delete(|change| {
            change.execute("DELETE FROM niches WHERE site = ?1 AND id = ?2", [site, id])?;
            Ok(())
        })
    }

    /// Whether someone follows this niche.
    pub fn follows_niche(&self, site: &str, id: &str) -> Result<bool> {
        let sql = "SELECT 1 FROM niches WHERE site = ?1 AND id = ?2";
        Ok(self.lock().db.prepare_cached(sql)?.exists([site, id])?)
    }

    /// The niches that someone follows, by name. Only with what [`follow_niche`](Self::follow_niche) keeps
    /// of them: the name and the picture.
    pub fn followed_niches(&self) -> Result<Vec<SiteNiche>> {
        let sql =
            "SELECT site, id, name, picture, since FROM niches ORDER BY lowercase(name), site, id";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map([], read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Updates the name and picture of a niche that someone follows.
    pub(crate) fn looked_up_niche(&self, SiteNiche { site, item }: &SiteNiche) -> Result<()> {
        self.unless_incognito(|change, _| {
            let sql = "UPDATE niches SET name = ?3, picture = coalesce(?4, picture)
                       WHERE site = ?1 AND id = ?2";
            change.prepare_cached(sql)?.execute(params![site, item.id, item.name, item.picture])?;
            Ok(())
        })
    }
}

/// Returns whether it is new.
pub fn add(change: &Connection, SiteNiche { site, item }: &SiteNiche, since: i64) -> Result<bool> {
    let sql = "INSERT INTO niches (site, id, name, picture, since) VALUES (?1, ?2, ?3, ?4, ?5)
               ON CONFLICT DO NOTHING";
    let values = params![site, item.id, item.name, item.picture, since];
    Ok(change.prepare_cached(sql)?.execute(values)? > 0)
}

pub fn read(row: &Row) -> rusqlite::Result<SiteNiche> {
    let item = Niche {
        id: row.get("id")?,
        name: row.get("name")?,
        picture: row.get("picture")?,
        description: None,
        members: None,
        videos: None,
    };
    Ok(SiteNiche { site: row.get("site")?, item })
}
