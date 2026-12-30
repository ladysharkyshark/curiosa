//! The licenses of everything inside the app. Most of them ask for their text to come with it.

use std::collections::HashMap;

use curiosa_core::l10n;
use iced::widget::{column, container, row, text};
use iced::{Bottom, Fill, padding};
use serde::Deserialize;

use crate::{Element, downloads, look, reach, settings};

/// `licenses.sh` makes it.
const LIST: &str = include_str!("../licenses.json");

#[derive(Deserialize)]
pub struct Licenses {
    libraries: Vec<Library>,
    licenses: HashMap<String, License>,
    /// Whose license is shown.
    #[serde(skip)]
    open: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    name: String,
    artifact_version: Option<String>,
    description: Option<String>,
    website: Option<String>,
    licenses: Vec<String>,
}

#[derive(Deserialize)]
struct License {
    name: String,
    content: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Shows the license of one, or hides it again.
    Toggle(usize),
    Website(String),
}

impl Licenses {
    pub fn read() -> Self {
        let mut licenses: Self = serde_json::from_str(LIST).expect("a test reads it");
        licenses.libraries.sort_by_key(|library| library.name.to_lowercase());
        licenses
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::Toggle(library) => {
                self.open = (self.open != Some(library)).then_some(library);
            }
            Message::Website(address) => downloads::show(address),
        }
    }

    pub fn view(&self) -> Element<'_> {
        let back = look::action(look::Icon::Back, l10n().privacy_tab());
        let back = reach::button(back, Some(settings::open(None)));
        let libraries = self.libraries.iter().enumerate();
        let libraries = libraries.map(|(index, library)| self.library(index, library));
        column![
            back,
            look::heading(l10n().licenses(), 26.0),
            text(l10n().licenses_help()).style(text::secondary),
            column(libraries),
        ]
        .spacing(8)
        .into()
    }

    fn library<'a>(&'a self, index: usize, library: &'a Library) -> Element<'a> {
        let licenses = || library.licenses.iter().map(|license| &self.licenses[license]);
        let version = library.artifact_version.as_deref();
        let names = licenses().map(|license| text(&license.name).style(text::secondary).into());
        let title = row![
            text(&library.name).size(17).font(look::BOLD),
            version.map(|version| text(version).style(text::secondary)),
            container(row(names).spacing(16)).align_right(Fill),
        ];
        let title = title.spacing(10).align_y(Bottom);
        let title = iced::widget::button(title).padding([10, 0]).width(Fill).style(look::plain);
        let title = reach::button(title, Some(message(Message::Toggle(index))));
        if self.open != Some(index) {
            return title;
        }
        let website = library.website.as_deref().map(|website| {
            let button = iced::widget::button(text(website)).padding(0).style(look::link);
            reach::button(button, Some(message(Message::Website(website.into()))))
        });
        let texts = licenses().map(|license| text(license.content.trim_matches('\n')).into());
        let content = column![
            library.description.as_deref().map(|words| text(words.trim())),
            website,
            column(texts).spacing(24).padding(padding::top(12)),
        ];
        let content = container(content.spacing(4)).padding(16).width(Fill).style(look::panel);
        column![title, content].into()
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Settings(settings::Message::License(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CI also compares the list with the dependencies: `licenses.sh --check`.
    #[test]
    fn everything_has_the_text_of_its_license() {
        let licenses = Licenses::read();
        for name in ["iced", "wasmtime", "BoringSSL", "SQLite", "GStreamer", "Alegreya Sans"] {
            assert!(licenses.libraries.iter().any(|library| library.name == name), "{name}");
        }
        for library in &licenses.libraries {
            assert!(!library.licenses.is_empty(), "{}", library.name);
            for license in &library.licenses {
                assert!(licenses.licenses[license].content.len() > 100, "{}", library.name);
            }
        }
    }
}
