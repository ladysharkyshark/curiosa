use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Library, LibraryError, Result};

/// What someone chose, and what stays the same from one start to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// From 0 to 1.
    pub volume: f64,
    /// Separate, so that the volume is the same again afterwards.
    pub muted: bool,
    /// The best quality to play, such as 720, or `None` to choose it automatically.
    pub max_height: Option<u32>,
    /// Whether new videos stay out of the history.
    pub history_paused: bool,
    /// Where downloads go, or `None` for the usual folder.
    pub download_folder: Option<PathBuf>,
    /// The best quality to download, such as 1080, or `None` for the best that there is.
    pub download_height: Option<u32>,
    /// How many downloads run at the same time.
    pub downloads_at_once: usize,
    /// The IDs of sites that are turned off.
    pub sites_off: Vec<String>,
    /// For what only one of the apps has.
    pub other: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            max_height: None,
            history_paused: false,
            download_folder: None,
            download_height: None,
            downloads_at_once: 2,
            sites_off: vec![],
            other: BTreeMap::new(),
        }
    }
}

impl Library {
    /// The settings now.
    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    /// Changes the settings. Incognito, this only lasts until it is turned off.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut state = self.lock();
        let mut settings = state.settings.clone();
        change(&mut settings);
        if !state.incognito && settings != state.settings {
            let json = serde_json::to_string(&settings)
                .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
            let sql = "INSERT OR REPLACE INTO settings (key, json) VALUES (1, ?1)";
            state.db.execute(sql, [json]).map_err(LibraryError::from)?;
        }
        state.settings = settings;
        Ok(())
    }
}

pub fn load(db: &Connection) -> Result<Settings> {
    let json: Option<String> =
        db.query_row("SELECT json FROM settings", [], |row| row.get(0)).optional()?;
    let settings = json.map(|json| serde_json::from_str(&json)).transpose();
    // Starting with the usual settings is better than not starting.
    let settings = settings.unwrap_or_else(|error| {
        log::error!("could not read the settings: {error}");
        None
    });
    Ok(settings.unwrap_or_default())
}
