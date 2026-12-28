//! Asks for a password before it shows anything.
//!
//! This keeps people out who use the same computer account for a moment. It encrypts nothing, so
//! someone who can read the files of the account can read the library too.

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use curiosa_core::{Library, LibraryError, l10n};
use iced::widget::{button, column, container, text, text_input};
use iced::{Fill, Task, Theme, padding};

use crate::{Element, look};

/// The field for the password.
pub const PASSWORD: &str = "password";
/// The keys of this app's own settings in the library.
const HASH: &str = "lock";
const AWAY: &str = "lock_away";

#[derive(Debug, Clone)]
pub enum Message {
    Typed(String),
    Submit,
    /// Whether the password was right.
    Checked(bool),
}

/// The page that hides everything else.
#[derive(Default)]
pub struct Lock {
    typed: String,
    checking: bool,
    wrong: bool,
}

/// Whether there is a password.
pub fn is_set(library: &Library) -> bool {
    library.settings().other.contains_key(HASH)
}

/// Whether it locks by itself when nobody uses the window.
pub fn locks_away(library: &Library) -> bool {
    is_set(library) && library.settings().other.contains_key(AWAY)
}

pub fn set_away(library: &Library, away: bool) -> Result<(), LibraryError> {
    library.change_settings(|settings| {
        if away {
            settings.other.insert(AWAY.into(), "yes".into());
        } else {
            settings.other.remove(AWAY);
        }
    })
}

/// Sets a new password. This takes a moment, on purpose.
pub fn set(library: &Library, password: &str) -> Result<(), String> {
    let hash = Argon2::default().hash_password(password.as_bytes());
    let hash = hash.map_err(|error| l10n().lock_not_changed(error.to_string()))?.to_string();
    let change = library.change_settings(|settings| {
        settings.other.insert(HASH.into(), hash);
    });
    change.map_err(|error| l10n().lock_not_changed(error.to_string()))
}

pub fn remove(library: &Library) -> Result<(), LibraryError> {
    library.change_settings(|settings| {
        settings.other.remove(HASH);
        settings.other.remove(AWAY);
    })
}

/// Whether this is the password. This takes a moment too.
pub fn is_right(library: &Library, password: &str) -> bool {
    let settings = library.settings();
    let Some(hash) = settings.other.get(HASH) else { return true };
    PasswordHash::new(hash)
        .is_ok_and(|hash| Argon2::default().verify_password(password.as_bytes(), &hash).is_ok())
}

impl Lock {
    pub fn typed(&mut self, words: String) {
        self.typed = words;
        self.wrong = false;
    }

    pub fn submit(&mut self, library: &Library) -> Task<crate::Message> {
        if self.checking {
            return Task::none();
        }
        self.checking = true;
        let (library, password) = (library.clone(), std::mem::take(&mut self.typed));
        let check = async move {
            let check = tokio::task::spawn_blocking(move || is_right(&library, &password));
            check.await.unwrap_or(false)
        };
        Task::perform(check, |right| crate::Message::Lock(Message::Checked(right)))
    }

    pub fn failed(&mut self) {
        self.checking = false;
        self.wrong = true;
    }

    pub fn view(&self) -> Element<'_> {
        let field = text_input("", &self.typed)
            .id(PASSWORD)
            .secure(true)
            .on_input(|words| crate::Message::Lock(Message::Typed(words)))
            .on_submit(crate::Message::Lock(Message::Submit))
            .size(18)
            .padding([12, 14])
            .style(look::field);
        let field = container(field)
            .style(|theme: &Theme| container::background(theme.palette().background));
        let unlock =
            button(container(text(l10n().unlock()).size(17).font(look::BOLD)).center(Fill))
                .width(Fill)
                .height(48)
                .padding(0)
                .style(look::primary)
                .on_press_maybe((!self.checking).then_some(crate::Message::Lock(Message::Submit)));
        let state = if self.checking {
            text(l10n().checking())
        } else if self.wrong {
            text(l10n().password_wrong()).style(text::warning)
        } else {
            text("")
        };
        let form = column![
            container(look::name(72.0)).padding(padding::bottom(16)),
            text(l10n().password()).size(17),
            field,
            unlock,
            state,
        ];
        container(form.spacing(8).width(340)).center(Fill).style(look::panel).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_password_unlocks() {
        let library = Library::in_memory().unwrap();
        assert!(!is_set(&library));
        set(&library, "correct horse").unwrap();
        set_away(&library, true).unwrap();
        assert!(is_set(&library) && locks_away(&library));
        assert!(is_right(&library, "correct horse"));
        assert!(!is_right(&library, "wrong horse"));
        assert!(!is_right(&library, ""));
        let settings = library.settings();
        assert!(!settings.other.values().any(|value| value.contains("horse")));

        // A damaged one lets nobody in.
        library
            .change_settings(|settings| drop(settings.other.insert(HASH.into(), "?".into())))
            .unwrap();
        assert!(!is_right(&library, "correct horse"));
        remove(&library).unwrap();
        assert!(!is_set(&library) && !locks_away(&library));
    }
}
