//! The accounts that someone is logged in to.

use rusqlite::{Connection, OptionalExtension, params};

use super::{Library, Result, answers};
use crate::http::{Cookie, Engine};
use crate::types::Account;

/// Someone's account on a site.
#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    /// The ID of the site.
    pub site: String,
    /// Who they are there.
    pub account: Account,
}

impl Library {
    /// The accounts that someone is logged in to, by site.
    pub fn logins(&self) -> Result<Vec<Login>> {
        let sql = "SELECT site, name, premium FROM logins ORDER BY site";
        let state = self.lock();
        let mut query = state.db.prepare_cached(sql)?;
        let rows = query.query_map([], |row| {
            let account = Account { name: row.get("name")?, premium: row.get("premium")? };
            Ok(Login { site: row.get("site")?, account })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets the login for a site. The browser that it came from stays logged in.
    pub fn log_out(&self, site: &str) -> Result<()> {
        self.delete(|change| {
            change.execute("DELETE FROM logins WHERE site = ?1", [site])?;
            answers::forget_answers(change, Some(site))?;
            Ok(())
        })
    }

    pub(crate) fn log_in(&self, login: &Login, cookies: &[Cookie], engine: Engine) -> Result<()> {
        self.write(|change, _| {
            let sql = "INSERT OR REPLACE INTO logins (site, name, premium, engine, cookies)
                       VALUES (?1, ?2, ?3, ?4, ?5)";
            let Login { site, account } = login;
            // Another account follows others.
            let other = "DELETE FROM feeds WHERE site = ?1
                         AND NOT EXISTS (SELECT 1 FROM logins WHERE site = ?1 AND name = ?2)";
            change.execute(other, [site, &account.name])?;
            answers::forget_answers(change, Some(site))?;
            change.execute(
                sql,
                params![
                    site,
                    account.name,
                    account.premium,
                    engine == Engine::Firefox,
                    to_json(cookies)?
                ],
            )?;
            Ok(())
        })
    }

    /// The cookies to send to a site, and what kind of browser they are from. None if it is
    /// incognito.
    pub(crate) fn login(&self, site: &str) -> Result<Option<(Vec<Cookie>, Engine)>> {
        let state = self.lock();
        if state.incognito { Ok(None) } else { cookies(&state.db, site) }
    }

    /// Saves what a site changed, as pairs of the old and the new cookie.
    pub(crate) fn renew_login(&self, site: &str, changes: &[(Cookie, Cookie)]) -> Result<()> {
        self.unless_incognito(|change, _| {
            // Someone logged out in the meantime.
            let Some((mut cookies, _)) = cookies(change, site)? else { return Ok(()) };
            for cookie in &mut cookies {
                // Also finds nothing if they logged in to another account in the meantime.
                if let Some((_, new)) = changes.iter().find(|(old, _)| old == cookie) {
                    *cookie = new.clone();
                }
            }
            let sql = "UPDATE logins SET cookies = ?2 WHERE site = ?1";
            change.prepare_cached(sql)?.execute(params![site, to_json(&cookies)?])?;
            Ok(())
        })
    }
}

fn cookies(db: &Connection, site: &str) -> Result<Option<(Vec<Cookie>, Engine)>> {
    let mut query = db.prepare_cached("SELECT cookies, engine FROM logins WHERE site = ?1")?;
    let row = query.query_row([site], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)));
    let Some((json, firefox)) = row.optional()? else { return Ok(None) };
    let cookies = serde_json::from_str(&json)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(Some((cookies, if firefox { Engine::Firefox } else { Engine::Chromium })))
}

fn to_json(cookies: &[Cookie]) -> Result<String> {
    let json = serde_json::to_string(cookies);
    Ok(json.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?)
}
