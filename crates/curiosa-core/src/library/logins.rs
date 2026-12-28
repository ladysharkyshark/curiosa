//! The accounts that someone is logged in to.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{Library, Result, answers, watched_there};
use crate::http::{Cookie, Engine, Token};
use crate::types::Account;

/// Someone's account on a site.
#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    /// The ID of the site.
    pub site: String,
    /// Who they are there.
    pub account: Account,
}

/// What a site gets to know who someone is.
#[derive(Clone, Debug)]
pub(crate) enum Secret {
    /// From a browser of this kind.
    Cookies(Vec<Cookie>, Engine),
    /// Made on the site.
    Token(Token),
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
        self.forget_recommendations();
        self.delete(|change| {
            change.execute("DELETE FROM logins WHERE site = ?1", [site])?;
            watched_there::forget(change, site)?;
            answers::forget_answers(change, Some(site))?;
            Ok(())
        })
    }

    pub(crate) fn log_in(&self, login: &Login, secret: &Secret) -> Result<()> {
        let (cookies, engine, token) = match secret {
            Secret::Cookies(cookies, engine) => (&cookies[..], *engine, None),
            Secret::Token(token) => (&[][..], Engine::default(), Some(to_json(token)?)),
        };
        self.write(|change, _| {
            let sql = "INSERT OR REPLACE INTO logins (site, name, premium, engine, cookies, token)
                       VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
            let Login { site, account } = login;
            // Another account follows others, and has watched others.
            let same = "SELECT 1 FROM logins WHERE site = ?1 AND name = ?2";
            if !change.prepare_cached(same)?.exists([site, &account.name])? {
                change.execute("DELETE FROM feeds WHERE site = ?1", [site])?;
                watched_there::forget(change, site)?;
            }
            answers::forget_answers(change, Some(site))?;
            change.execute(
                sql,
                params![
                    site,
                    account.name,
                    account.premium,
                    engine == Engine::Firefox,
                    to_json(cookies)?,
                    token
                ],
            )?;
            Ok(())
        })
    }

    /// What to send to a site. None if it is incognito.
    pub(crate) fn login(&self, site: &str) -> Result<Option<Secret>> {
        let state = self.lock();
        if state.incognito { Ok(None) } else { secret(&state.db, site) }
    }

    /// Saves what a site changed, as pairs of the old and the new cookie.
    pub(crate) fn renew_login(&self, site: &str, changes: &[(Cookie, Cookie)]) -> Result<()> {
        self.unless_incognito(|change, _| {
            // Someone logged out in the meantime.
            let Some(Secret::Cookies(mut cookies, _)) = secret(change, site)? else {
                return Ok(());
            };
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

fn secret(db: &Connection, site: &str) -> Result<Option<Secret>> {
    let mut query =
        db.prepare_cached("SELECT cookies, engine, token FROM logins WHERE site = ?1")?;
    let read = |row: &rusqlite::Row| {
        if let Some(token) = row.get::<_, Option<String>>("token")? {
            return Ok(Secret::Token(from_json(&token)?));
        }
        let engine = if row.get("engine")? { Engine::Firefox } else { Engine::Chromium };
        Ok(Secret::Cookies(from_json(&row.get::<_, String>("cookies")?)?, engine))
    };
    Ok(query.query_row([site], read).optional()?)
}

fn from_json<T: DeserializeOwned>(json: &str) -> rusqlite::Result<T> {
    serde_json::from_str(json)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn to_json(value: &(impl Serialize + ?Sized)) -> Result<String> {
    let json = serde_json::to_string(value);
    Ok(json.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?)
}
