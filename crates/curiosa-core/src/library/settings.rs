use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Library, Result};
use crate::SettingValues;
use crate::What;
use crate::types::HomeSection;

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
    /// Whether videos that were made with AI stay out of all lists.
    pub hide_ai: bool,
    /// Where downloads go, or `None` for the usual folder.
    pub download_folder: Option<PathBuf>,
    /// The best quality to download, such as 1080, or `None` for the best that there is.
    pub download_height: Option<u32>,
    /// How many downloads run at the same time.
    pub downloads_at_once: usize,
    /// What the start page showed last.
    pub home: HomeTab,
    /// The IDs of sites that are turned off.
    pub sites_off: Vec<String>,
    /// What someone changed in the settings of plugins, by the ID of the site. Use
    /// [`Core::change_plugin_setting`](crate::Core::change_plugin_setting), which checks the values.
    pub plugins: BTreeMap<String, SettingValues>,
    /// The IDs of sites that are told what someone watches. Ask
    /// [`Core::sends_watched`](crate::Core::sends_watched) whether to do it.
    pub send_watched: Vec<String>,
    /// The IDs of sites that are told what someone likes. Ask
    /// [`Core::sends_favourites`](crate::Core::sends_favourites) whether to do it.
    pub send_favourites: Vec<String>,
    /// For what only one of the apps has.
    pub other: BTreeMap<String, String>,
}

/// The tabs of the start page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeTab {
    /// What Curiosa recommends, see [`Core::recommend`](crate::Core::recommend).
    #[default]
    Recommended,
    /// See [`HomeSection::Popular`].
    Popular,
    /// See [`HomeSection::Newest`].
    Newest,
}

impl HomeTab {
    /// The list that it shows.
    pub fn what(self) -> What {
        match self {
            Self::Recommended => What::Recommended,
            Self::Popular => What::Home(HomeSection::Popular),
            Self::Newest => What::Home(HomeSection::Newest),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            max_height: None,
            history_paused: false,
            hide_ai: true,
            download_folder: None,
            download_height: None,
            downloads_at_once: 2,
            home: HomeTab::Recommended,
            sites_off: vec![],
            plugins: BTreeMap::new(),
            send_watched: vec![],
            send_favourites: vec![],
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
            save(&state.db, &settings)?;
        }
        state.settings = settings;
        Ok(())
    }

    /// Forgets the settings of a plugin, also while it is incognito. The next plugin with this ID can
    /// be from someone else, and must not get the address of a server.
    pub(super) fn forget_plugin_settings(&self, site: &str) -> Result<()> {
        let mut state = self.lock();
        let forget = |settings: &mut Settings| {
            settings.plugins.remove(site);
            settings.send_watched.retain(|other| other != site);
            settings.send_favourites.retain(|other| other != site);
        };
        let before = load(&state.db)?;
        let mut saved = before.clone();
        forget(&mut saved);
        if saved != before {
            save(&state.db, &saved)?;
        }
        forget(&mut state.settings);
        Ok(())
    }
}

fn save(db: &Connection, settings: &Settings) -> Result<()> {
    let json = serde_json::to_string(settings)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    db.execute("INSERT OR REPLACE INTO settings (key, json) VALUES (1, ?1)", [json])?;
    Ok(())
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
