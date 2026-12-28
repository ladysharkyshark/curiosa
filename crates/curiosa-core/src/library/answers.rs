//! What sites answered, for a while, so that they are not asked for the same again.

use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{Library, Result, millis};
use crate::Search;
use crate::types::HomeSection;

/// Of all answers together. A page of a list has about 15 kB.
const MAX_SIZE: i64 = 20_000_000;

/// What a site was asked for. Streams are not here on purpose: their addresses expire, and contain the
/// user's IP address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Question {
    Home(HomeSection),
    Search(Search),
    Favourites,
    /// By ID, like the next one.
    Creator(String),
    CreatorVideos(String),
    /// The ID of the video.
    Comments(String),
    /// By ID.
    Niche(String),
    /// What someone searched for, or nothing for all of them.
    Niches(Option<String>),
    /// How many videos the site has.
    Size,
}

impl Question {
    /// How long an answer is good enough. The addresses of pictures in it expire too.
    fn lasts(&self) -> Duration {
        const MINUTE: Duration = Duration::from_secs(60);
        match self {
            Self::Home(_) => 30 * MINUTE,
            Self::Search(_) | Self::CreatorVideos(_) => 60 * MINUTE,
            // These are few requests, and people expect to see what they or others just did.
            Self::Favourites | Self::Comments(_) => 10 * MINUTE,
            Self::Creator(_) | Self::Niche(_) | Self::Niches(_) | Self::Size => 24 * 60 * MINUTE,
        }
    }
}

/// Which page of which answer.
#[derive(Clone, Debug)]
pub struct Asked {
    pub site: String,
    /// The [`build`](crate::Site::build) of the plugin, because another one can read more or less.
    pub plugin: u64,
    pub question: Question,
    pub cursor: Option<String>,
}

/// Allows to keep an answer, if nothing happened since the question that forbids it.
#[derive(Clone, Copy, Debug)]
pub struct Permit(i64);

impl Library {
    /// The answer that was kept, if it is not too old. None if it is incognito, because it can be from
    /// someone's account.
    pub(crate) fn answer<T: DeserializeOwned>(&self, asked: &Asked) -> Result<Option<T>> {
        let state = self.lock();
        if state.incognito {
            return Ok(None);
        }
        // The clock can have been wrong.
        let sql = "SELECT answer FROM answers WHERE site = ?1 AND question = ?2 AND cursor = ?3
                   AND plugin = ?4 AND at <= ?5 AND until > ?5";
        let Asked { site, plugin, question, cursor } = asked;
        let cursor = cursor.as_deref().unwrap_or_default();
        let values =
            params![site, to_json(question)?, cursor, plugin.cast_signed(), (state.clock)()];
        let mut query = state.db.prepare_cached(sql)?;
        let json: Option<String> = query.query_row(values, |row| row.get(0)).optional()?;
        // One from another version of the app can look different.
        Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
    }

    /// Has to be asked for before the question, and is `None` if the answer must not be kept.
    pub(crate) fn permit(&self, question: &Question) -> Result<Option<Permit>> {
        let state = self.lock();
        // Comments are only loaded for what someone watches.
        let private = matches!(question, Question::Comments(_)) && state.settings.history_paused;
        if state.incognito || private {
            return Ok(None);
        }
        round(&state.db).map(Permit).map(Some)
    }

    /// Keeps an answer. The first page of a list replaces all of its pages, because the others don't
    /// fit to it any more: videos could be missing in between.
    pub(crate) fn keep(
        &self,
        asked: &Asked,
        answer: &impl Serialize,
        permit: Permit,
    ) -> Result<()> {
        self.unless_incognito(|change, now| {
            if round(change)? != permit.0 {
                return Ok(());
            }
            let Asked { site, plugin, question, cursor } = asked;
            let (question, lasts) = (to_json(question)?, millis(question.lasts()));
            let at = match cursor {
                None => {
                    forget_answer(change, site, &question)?;
                    now
                }
                Some(_) => {
                    let sql = "SELECT at FROM answers WHERE site = ?1 AND question = ?2
                               AND cursor = '' AND plugin = ?3 AND at <= ?4 AND until > ?4";
                    let mut query = change.prepare_cached(sql)?;
                    let first = query
                        .query_row(params![site, question, plugin.cast_signed(), now], |row| {
                            row.get(0)
                        });
                    // Someone looks at this list for so long that it is old.
                    let Some(at) = first.optional()? else { return Ok(()) };
                    at
                }
            };
            let sql = "INSERT OR REPLACE INTO answers
                       (site, question, cursor, plugin, at, until, answer)
                       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";
            let cursor = cursor.as_deref().unwrap_or_default();
            let values = params![
                site,
                question,
                cursor,
                plugin.cast_signed(),
                at,
                at + lasts,
                to_json(answer)?
            ];
            change.prepare_cached(sql)?.execute(values)?;
            delete_old(change, now)?;
            // The oldest ones, until the others fit.
            let sql = "DELETE FROM answers WHERE key IN (SELECT key FROM (
                           SELECT key, sum(octet_length(answer)) OVER (ORDER BY at DESC, key DESC)
                           AS size FROM answers) WHERE size > ?1)";
            change.prepare_cached(sql)?.execute([MAX_SIZE])?;
            Ok(())
        })
    }

    /// Forgets the answer to a question, so that the site is asked again. Without a site, it is about
    /// all of them.
    pub(crate) fn ask_again(&self, site: Option<&str>, question: &Question) -> Result<()> {
        let question = to_json(question)?;
        self.update(|change| {
            let sql = "DELETE FROM answers WHERE question = ?2 AND (?1 IS NULL OR site = ?1)";
            change.prepare_cached(sql)?.execute(params![site, question])?;
            Ok(())
        })
    }
}

/// Forgets the answers of a site, or of all, and also the ones that are still on their way.
pub fn forget_answers(change: &Connection, site: Option<&str>) -> Result<()> {
    change.execute("DELETE FROM answers WHERE ?1 IS NULL OR site = ?1", [site])?;
    change.execute("UPDATE answers_state SET round = round + 1", [])?;
    Ok(())
}

/// Forgets what is about one thing, and also what is still on its way.
pub fn forget_about(change: &Connection, site: &str, questions: &[Question]) -> Result<()> {
    for question in questions {
        forget_answer(change, site, &to_json(question)?)?;
    }
    change.execute("UPDATE answers_state SET round = round + 1", [])?;
    Ok(())
}

/// Nobody will read these again.
pub fn delete_old(change: &Connection, now: i64) -> Result<()> {
    change.prepare_cached("DELETE FROM answers WHERE until <= ?1 OR at > ?1")?.execute([now])?;
    Ok(())
}

fn forget_answer(change: &Connection, site: &str, question: &str) -> Result<()> {
    let sql = "DELETE FROM answers WHERE site = ?1 AND question = ?2";
    change.prepare_cached(sql)?.execute([site, question])?;
    Ok(())
}

fn round(db: &Connection) -> Result<i64> {
    Ok(db.prepare_cached("SELECT round FROM answers_state")?.query_row([], |row| row.get(0))?)
}

fn to_json(value: &impl Serialize) -> Result<String> {
    let json = serde_json::to_string(value);
    Ok(json.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?)
}
