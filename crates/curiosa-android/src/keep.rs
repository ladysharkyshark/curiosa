//! What stays on this phone, and what doesn't: incognito, backups, and deleting everything.

use curiosa_core::l10n;

use crate::core::{Core, Problem};

#[uniffi::export]
impl Core {
    /// Whether nothing new is kept.
    pub fn is_incognito(&self) -> bool {
        self.core.library().incognito()
    }

    /// Before it is turned off, close everything that shows what someone did, so that nothing of it is left.
    pub fn set_incognito(&self, on: bool) -> Result<(), Problem> {
        log::info!("incognito: {on}");
        Ok(self.core.library().set_incognito(on)?)
    }

    /// The content of a file with history, playlists, subscriptions and marks.
    pub fn export_library(&self) -> Result<String, Problem> {
        let export = self.core.library().export();
        export.map_err(|error| Problem::Library { words: l10n().export_failed(error.to_string()) })
    }

    /// Adds what such a file has, and says how much that is.
    pub fn import_library(&self, file: String) -> Result<String, Problem> {
        let added = self.core.library().import(&file);
        let added = added
            .map_err(|error| Problem::Library { words: l10n().import_failed(error.to_string()) })?;
        Ok(l10n().imported(added.history, added.subscriptions, added.niches, added.playlist_videos))
    }

    /// Deletes what an export has, and says so.
    pub fn delete_everything(&self) -> Result<String, Problem> {
        let deleted = self.core.library().delete_everything();
        deleted.map_err(|error| Problem::Library {
            words: l10n().deleted_not_everything(error.to_string()),
        })?;
        Ok(l10n().deleted_everything())
    }
}

/// Says that Android didn't write the file of an export.
#[uniffi::export]
pub fn export_not_written(error: String) -> String {
    l10n().export_not_written(error)
}

/// Says that Android didn't read a file to import.
#[uniffi::export]
pub fn import_not_read(error: String) -> String {
    l10n().import_not_read(error)
}

#[cfg(test)]
mod tests {
    use crate::made_up;

    #[test]
    fn a_backup_brings_everything_back() {
        let core = made_up::core();
        core.create_playlist("Evening".into()).unwrap();
        let ann = curiosa_core::SiteCreator {
            site: "alpha".into(),
            item: curiosa_core::types::CreatorItem {
                id: "ann".into(),
                name: "Ann of Alpha".into(),
                avatar: None,
                ai: false,
            },
        };
        core.core.library().subscribe(&ann).unwrap();
        let file = core.export_library().unwrap();
        core.delete_everything().unwrap();
        assert!(core.core.library().subscriptions().unwrap().is_empty());
        let told = core.import_library(file).unwrap();
        assert!(told.contains("New subscriptions: 1."), "{told}");
        assert!(core.import_library("{}".into()).is_err());
    }

    #[test]
    fn incognito_can_be_the_start_and_keeps_nothing() {
        let core = made_up::core();
        core.set_incognito(true).unwrap();
        assert!(core.is_incognito());
        assert!(core.create_playlist("Evening".into()).is_err());
        let mut settings = core.settings();
        settings.previews = false;
        settings.start_incognito = true;
        core.change_settings(settings.clone()).unwrap();
        assert_eq!(core.settings(), settings);
        core.set_incognito(false).unwrap();
        assert!(core.settings().previews && !core.settings().start_incognito);
    }
}
