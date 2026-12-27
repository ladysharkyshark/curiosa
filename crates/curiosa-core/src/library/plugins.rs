//! Which plugins are installed, and where they come from. The files are next to the library.
//!
//! This is no trace of what someone watches, so it also changes while the library is incognito.
//! Otherwise updates would stop.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{Library, Result, answers};
use crate::Index;

/// A plugin from a repo, and what is known of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstalledRow {
    pub site: String,
    pub name: String,
    pub key: String,
    pub repo: String,
    pub highest: u32,
    pub went_back: Option<u32>,
    pub skipped: Option<u32>,
    pub problem: Option<String>,
    pub files: Vec<FileRow>,
}

/// One version of a plugin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRow {
    pub version: u32,
    pub api: String,
    pub site_hosts: Vec<String>,
    pub media_hosts: Vec<String>,
    pub waiting: bool,
}

/// A repo. Times are in milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepoRow {
    pub address: String,
    pub contents: Option<Index>,
    pub checked: Option<i64>,
    pub due: i64,
    pub problem: Option<String>,
}

impl Library {
    /// All plugins that something is known of, by ID.
    pub(crate) fn installed(&self) -> Result<Vec<InstalledRow>> {
        let state = self.lock();
        let mut query = state.db.prepare_cached("SELECT * FROM plugins ORDER BY site")?;
        let rows = query.query_map([], read)?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|row| with_files(&state.db, row)).collect()
    }

    /// What is known of one plugin.
    pub(crate) fn installed_plugin(&self, site: &str) -> Result<Option<InstalledRow>> {
        let state = self.lock();
        let mut query = state.db.prepare_cached("SELECT * FROM plugins WHERE site = ?1")?;
        let row = query.query_row([site], read).optional()?;
        row.map(|row| with_files(&state.db, row)).transpose()
    }

    /// Saves everything about a plugin at once. For a plugin of someone `new`, it also forgets the
    /// login and the settings of the site, so that they don't get them.
    pub(crate) fn put_plugin(&self, plugin: &InstalledRow, new: bool) -> Result<()> {
        if new {
            self.forget_plugin_settings(&plugin.site)?;
        }
        self.update(|change| {
            if new {
                change.execute("DELETE FROM logins WHERE site = ?1", [&plugin.site])?;
                answers::forget_answers(change, Some(&plugin.site))?;
            }
            change.execute("DELETE FROM plugins WHERE site = ?1", [&plugin.site])?;
            let InstalledRow { site, name, key, repo, highest, went_back, skipped, problem, files } =
                plugin;
            change.execute(
                "INSERT INTO plugins (site, name, author, repo, highest, went_back, skipped, problem)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![site, name, key, repo, highest, went_back, skipped, problem],
            )?;
            for FileRow { version, api, site_hosts, media_hosts, waiting } in files {
                change.execute(
                    "INSERT INTO plugin_files (site, version, api, site_hosts, media_hosts, waiting)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![site, version, api, json(site_hosts)?, json(media_hosts)?, waiting],
                )?;
            }
            Ok(())
        })
    }

    /// Forgets a plugin, its settings and the login of its site.
    pub(crate) fn remove_plugin_row(&self, site: &str) -> Result<()> {
        self.forget_plugin_settings(site)?;
        self.delete(|change| {
            change.execute("DELETE FROM logins WHERE site = ?1", [site])?;
            answers::forget_answers(change, Some(site))?;
            change.execute("DELETE FROM plugins WHERE site = ?1", [site])?;
            Ok(())
        })
    }

    /// All repos, in the order in which they were added.
    pub(crate) fn repos(&self) -> Result<Vec<RepoRow>> {
        let state = self.lock();
        let mut query = state.db.prepare_cached("SELECT * FROM plugin_repos ORDER BY rowid")?;
        let rows = query.query_map([], |row| {
            Ok(RepoRow {
                address: row.get("address")?,
                // One that can't be read is only missing until the next check.
                contents: row
                    .get::<_, Option<String>>("contents")?
                    .and_then(|json| serde_json::from_str(&json).ok()),
                checked: row.get("checked")?,
                due: row.get("due")?,
                problem: row.get("problem")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a repo, unless it is there already. Returns whether it is new.
    pub(crate) fn add_repo_row(&self, address: &str) -> Result<bool> {
        let sql = "INSERT OR IGNORE INTO plugin_repos (address) VALUES (?1)";
        self.update(|change| Ok(change.execute(sql, [address])? > 0))
    }

    /// Saves what a check found. Does nothing if the repo was removed in the meantime.
    pub(crate) fn update_repo(&self, repo: &RepoRow) -> Result<()> {
        let RepoRow { address, contents, checked, due, problem } = repo;
        let contents = contents.as_ref().map(json).transpose()?;
        self.update(|change| {
            change.execute(
                "UPDATE plugin_repos SET contents = ?2, checked = ?3, due = ?4, problem = ?5
                 WHERE address = ?1",
                params![address, contents, checked, due, problem],
            )?;
            Ok(())
        })
    }

    /// Forgets a repo. Plugins from it stay.
    pub(crate) fn remove_repo_row(&self, address: &str) -> Result<()> {
        self.update(|change| {
            change.execute("DELETE FROM plugin_repos WHERE address = ?1", [address])?;
            Ok(())
        })
    }

    /// The time in milliseconds.
    pub(crate) fn now_millis(&self) -> i64 {
        (self.lock().clock)()
    }
}

/// Without the files.
fn read(row: &Row) -> rusqlite::Result<InstalledRow> {
    Ok(InstalledRow {
        site: row.get("site")?,
        name: row.get("name")?,
        key: row.get("author")?,
        repo: row.get("repo")?,
        highest: row.get("highest")?,
        went_back: row.get("went_back")?,
        skipped: row.get("skipped")?,
        problem: row.get("problem")?,
        files: vec![],
    })
}

fn with_files(db: &Connection, mut plugin: InstalledRow) -> Result<InstalledRow> {
    let sql = "SELECT * FROM plugin_files WHERE site = ?1 ORDER BY version";
    let mut query = db.prepare_cached(sql)?;
    let rows = query.query_map([&plugin.site], |row| {
        Ok(FileRow {
            version: row.get("version")?,
            api: row.get("api")?,
            site_hosts: list(row.get("site_hosts")?)?,
            media_hosts: list(row.get("media_hosts")?)?,
            waiting: row.get("waiting")?,
        })
    })?;
    plugin.files = rows.collect::<rusqlite::Result<_>>()?;
    Ok(plugin)
}

fn list<T: DeserializeOwned>(json: String) -> rusqlite::Result<T> {
    serde_json::from_str(&json)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn json(value: &(impl Serialize + ?Sized)) -> rusqlite::Result<String> {
    let json = serde_json::to_string(value);
    json.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
