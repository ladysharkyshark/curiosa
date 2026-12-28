//! The settings of plugins: what someone may enter, and what the plugins get.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::repo::is_id;
use crate::types::{self, Features, Info, Setting, SettingKind};
use crate::{Core, LibraryError, Site};

/// The longest text that a setting takes, in bytes.
const MAX_TEXT: usize = 1000;
/// More than anyone would look at.
const MAX_SETTINGS: usize = 100;

/// The value of a plugin's setting.
///
/// The kind is saved with it. So an update of a plugin can't turn a text that someone wrote into an
/// address that it may connect to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SettingValue {
    /// Whether it is on.
    Toggle(bool),
    /// Within the limits of the setting.
    Number(u32),
    /// One line.
    Text(String),
    /// The ID of an option.
    Choice(String),
    /// The address of a server, such as `https://192.0.2.1:8443`.
    Server(String),
}

impl SettingValue {
    /// What someone typed into a field, or `None` for the default: an empty address removes the server.
    pub fn typed(kind: &SettingKind, words: &str) -> Result<Option<Self>, SettingError> {
        Ok(Some(match kind {
            SettingKind::Number(limits) => {
                let error = SettingError::Number { min: limits.min, max: limits.max };
                Self::Number(words.trim().parse().map_err(|_| error)?)
            }
            SettingKind::Server if words.trim().is_empty() => return Ok(None),
            SettingKind::Server => Self::Server(words.into()),
            _ => Self::Text(words.into()),
        }))
    }
}

impl From<SettingValue> for types::SettingValue {
    fn from(value: SettingValue) -> Self {
        match value {
            SettingValue::Toggle(on) => Self::Toggle(on),
            SettingValue::Number(number) => Self::Number(number),
            SettingValue::Text(text) => Self::Text(text),
            SettingValue::Choice(id) => Self::Choice(id),
            SettingValue::Server(address) => Self::Server(address),
        }
    }
}

/// The values of one plugin's settings, by their ID.
pub type SettingValues = BTreeMap<String, SettingValue>;

/// A setting of a plugin, and its value now.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginSetting {
    /// What it is.
    pub setting: Setting,
    /// The default if nobody changed it. Only a server that nobody entered has none.
    pub value: Option<SettingValue>,
}

/// Why a plugin doesn't take a value. [`words::setting_error`](crate::words::setting_error) explains
/// it.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SettingError {
    /// The plugin is gone, or has another version by now.
    #[error("there is no such setting")]
    NoSetting,
    /// It takes another kind of value, or this isn't one of its options.
    #[error("this value is of another kind")]
    WrongKind,
    /// The number is too small or too large.
    #[error("only takes numbers from {min} to {max}")]
    Number {
        /// The smallest that it takes.
        min: u32,
        /// The largest that it takes.
        max: u32,
    },
    /// The text is too long, or has line breaks or other control characters.
    #[error("only takes one line with up to {MAX_TEXT} bytes")]
    Text,
    /// This is not the address of a server.
    #[error("this is not the address of a server")]
    Address,
    /// The address is not HTTPS, so others in the network could read the login.
    #[error("only takes HTTPS addresses")]
    NotHttps,
    /// The address has a user name or password in it.
    #[error("the address has a login in it")]
    Login,
    /// It could not be saved.
    #[error(transparent)]
    Library(#[from] LibraryError),
}

/// Checks what someone entered, and returns what to save.
fn check(kind: &SettingKind, value: SettingValue) -> Result<SettingValue, SettingError> {
    match (kind, &value) {
        (SettingKind::Toggle(_), SettingValue::Toggle(_)) => Ok(value),
        (SettingKind::Number(limits), SettingValue::Number(number)) => {
            let types::NumberSetting { min, max, .. } = *limits;
            if (min..=max).contains(number) {
                Ok(value)
            } else {
                Err(SettingError::Number { min, max })
            }
        }
        (SettingKind::Text(_), SettingValue::Text(text)) => {
            let fine = text.len() <= MAX_TEXT && !text.contains(char::is_control);
            if fine { Ok(value) } else { Err(SettingError::Text) }
        }
        (SettingKind::Choice(choice), SettingValue::Choice(id)) => {
            let there = choice.options.iter().any(|option| option.id == *id);
            if there { Ok(value) } else { Err(SettingError::WrongKind) }
        }
        (SettingKind::Server, SettingValue::Server(address)) => {
            server(address).map(SettingValue::Server)
        }
        _ => Err(SettingError::WrongKind),
    }
}

/// Takes any address on a server, as people copy it from the browser. `https://` can be missing.
fn server(address: &str) -> Result<String, SettingError> {
    let address = address.trim();
    let full = if address.contains("://") { address.into() } else { format!("https://{address}") };
    let url = Url::parse(&full).map_err(|_| SettingError::Address)?;
    if url.scheme() != "https" {
        return Err(SettingError::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SettingError::Login);
    }
    Ok(url.origin().ascii_serialization())
}

fn default(kind: &SettingKind) -> Option<SettingValue> {
    Some(match kind {
        SettingKind::Toggle(on) => SettingValue::Toggle(*on),
        SettingKind::Number(number) => SettingValue::Number(number.default),
        SettingKind::Text(text) => SettingValue::Text(text.clone()),
        SettingKind::Choice(choice) => SettingValue::Choice(choice.default.clone()),
        SettingKind::Server => return None,
    })
}

/// What a setting has now. Saved values can be from another version of the plugin, so they are checked
/// again.
fn value(setting: &Setting, saved: &SettingValues) -> Option<SettingValue> {
    let saved = saved.get(&setting.id).cloned();
    saved.and_then(|saved| check(&setting.kind, saved).ok()).or_else(|| default(&setting.kind))
}

/// The values of all settings. A server that nobody entered is missing.
pub(crate) fn values(settings: &[Setting], saved: &SettingValues) -> SettingValues {
    let values = settings.iter().map(|setting| (setting.id.clone(), value(setting, saved)));
    values.filter_map(|(id, value)| Some((id, value?))).collect()
}

/// The server among the values. There is at most one.
pub(crate) fn server_of(values: &SettingValues) -> Option<&str> {
    values.values().find_map(|value| match value {
        SettingValue::Server(address) => Some(address.as_str()),
        _ => None,
    })
}

pub(crate) fn has_server(info: &Info) -> bool {
    info.settings.iter().any(|setting| setting.kind == SettingKind::Server)
}

/// Says what is wrong with the settings that a plugin describes, if anything is.
pub(crate) fn check_info(info: &Info) -> Result<(), String> {
    let settings = &info.settings;
    if settings.len() > MAX_SETTINGS {
        return Err(format!("it has more than {MAX_SETTINGS} settings"));
    }
    let mut ids = HashSet::new();
    for Setting { id, kind, .. } in settings {
        if !is_id(&id.replace('_', "-")) || !ids.insert(id) {
            return Err(format!("the ID of the setting {id:?} is not allowed or there twice"));
        }
        if default(kind).is_some_and(|value| check(kind, value).is_err()) {
            return Err(format!("the default of the setting {id:?} isn't one of its values"));
        }
    }
    if settings.iter().filter(|setting| setting.kind == SettingKind::Server).count() > 1 {
        return Err("it has more than one server".into());
    }
    // `//` would be the start of another server's name.
    let page = info.token_page.as_ref();
    if page.is_some_and(|page| !page.starts_with('/') || page.starts_with("//")) {
        return Err("the page for tokens is not a path".into());
    }
    Ok(())
}

impl Core {
    /// What someone can set for a plugin, and what it is now. Empty if there is no such plugin.
    pub fn plugin_settings(&self, site: &str) -> Vec<PluginSetting> {
        let saved = self.library().settings().plugins.remove(site).unwrap_or_default();
        let settings = self.site(site).map(|site| site.info().settings.clone());
        let settings = settings.unwrap_or_default().into_iter();
        settings.map(|setting| PluginSetting { value: value(&setting, &saved), setting }).collect()
    }

    /// Changes a setting of a plugin, or sets it back to its default with `None`. The next call uses
    /// it. The lists have to be loaded again then, and [`plugin_changes`](Self::plugin_changes) tells.
    ///
    /// For another server, this also logs out, because the login was for the one before. Incognito, a
    /// change only lasts until that is turned off, and the login stays.
    pub fn change_plugin_setting(
        &self,
        site: &str,
        id: &str,
        value: Option<SettingValue>,
    ) -> Result<(), SettingError> {
        let info = self.site(site).ok_or(SettingError::NoSetting)?;
        let setting = info.info().settings.iter().find(|setting| setting.id == id);
        let kind = &setting.ok_or(SettingError::NoSetting)?.kind;
        let value = value.map(|value| check(kind, value)).transpose()?;
        let library = self.library();
        let settings = library.settings();
        let before = settings.plugins.get(site).and_then(|values| values.get(id));
        if before == value.as_ref() {
            return Ok(());
        }
        if *kind == SettingKind::Server && !library.incognito() {
            library.log_out(site)?;
        }
        library.change_settings(|settings| {
            let values = settings.plugins.entry(site.into()).or_default();
            match value {
                Some(value) => values.insert(id.into(), value),
                None => values.remove(id),
            };
            settings.plugins.retain(|_, values| !values.is_empty());
        })?;
        self.0.loaded.changed();
        Ok(())
    }

    /// Whether to tell a site what someone watches: they turned that on and are logged in, and it isn't
    /// incognito.
    pub fn sends_watched(&self, site: &str) -> bool {
        let on = self.library().settings().send_watched.iter().any(|on| on == site);
        on && self.can_send(site, Features::REPORT_WATCHED | Features::REPORT_VIEW)
    }

    /// The same for what someone likes.
    pub fn sends_likes(&self, site: &str) -> bool {
        let on = self.library().settings().send_likes.iter().any(|on| on == site);
        on && self.can_send(site, Features::SET_LIKED)
    }

    /// The same for whom someone follows.
    pub fn sends_subscriptions(&self, site: &str) -> bool {
        let on = self.library().settings().send_subscriptions.iter().any(|on| on == site);
        on && self.can_send(site, Features::SET_SUBSCRIBED)
    }

    /// Whether the site has one of these features, and someone's login.
    fn can_send(&self, site: &str, features: Features) -> bool {
        let has = |site: Arc<dyn Site>| site.info().features.intersects(features);
        // Incognito, nobody is logged in.
        self.site(site).is_some_and(has) && self.is_logged_in(site)
    }

    /// Whether a plugin can't do anything yet, because it needs the address of a server.
    pub fn needs_server(&self, site: &str) -> bool {
        self.site(site).is_some_and(|site| has_server(site.info()) && site.server().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChoiceSetting, NumberSetting, SettingOption};

    #[test]
    fn reads_what_someone_typed() {
        let read = SettingValue::typed;
        let number = SettingKind::Number(NumberSetting { default: 5, min: 1, max: 9 });
        assert_eq!(read(&number, " 7 ").unwrap(), Some(SettingValue::Number(7)));
        for typed in ["", "a", "-1", "1.5", "99999999999"] {
            let error = read(&number, typed).unwrap_err();
            assert!(matches!(error, SettingError::Number { min: 1, max: 9 }), "{typed}");
        }
        assert_eq!(read(&SettingKind::Server, " ").unwrap(), None);
        let text = SettingKind::Text(String::new());
        assert_eq!(read(&text, "").unwrap(), Some(SettingValue::Text(String::new())));
    }

    fn choice() -> SettingKind {
        let option = |id: &str| SettingOption { id: id.into(), name: id.into() };
        SettingKind::Choice(ChoiceSetting {
            default: "a".into(),
            options: vec![option("a"), option("b")],
        })
    }

    #[test]
    fn finds_the_server() {
        for (typed, saved) in [
            ("https://example.com", "https://example.com"),
            (" HTTPS://Example.com:443/login?next=1#a\n", "https://example.com"),
            ("example.com:8443", "https://example.com:8443"),
            ("https://192.0.2.1:8443/", "https://192.0.2.1:8443"),
            ("https://[2001:db8::1]:8443", "https://[2001:db8::1]:8443"),
            ("nas", "https://nas"),
            ("localhost:8080", "https://localhost:8080"),
        ] {
            assert_eq!(server(typed).unwrap(), saved, "{typed}");
            assert_eq!(server(saved).unwrap(), saved);
        }
    }

    #[test]
    fn refuses_other_addresses() {
        use SettingError::{Address, Login, NotHttps};
        let error = |typed| server(typed).unwrap_err();
        for typed in ["", " ", "https://", "a b", "example.com:99999"] {
            assert!(matches!(error(typed), Address), "{typed}");
        }
        assert!(matches!(error("http://example.com"), NotHttps));
        assert!(matches!(error("file:///home"), NotHttps));
        assert!(matches!(error("https://a:b@example.com"), Login));
        assert!(matches!(error("a@example.com"), Login));
    }

    #[test]
    fn only_takes_what_fits() {
        use SettingValue::{Choice, Number, Server, Text, Toggle};
        let number = SettingKind::Number(NumberSetting { default: 24, min: 10, max: 100 });
        assert!(check(&number, Number(10)).is_ok() && check(&number, Number(100)).is_ok());
        let error = check(&number, Number(101)).unwrap_err();
        assert!(matches!(error, SettingError::Number { min: 10, max: 100 }));
        assert!(check(&choice(), Choice("b".into())).is_ok());
        assert!(check(&choice(), Choice("c".into())).is_err());
        let text = SettingKind::Text(String::new());
        assert!(check(&text, Text("é b".into())).is_ok());
        assert!(check(&text, Text("a\nb".into())).is_err());
        assert!(check(&text, Text("a".repeat(MAX_TEXT + 1))).is_err());
        assert!(check(&text, Toggle(true)).is_err());
        assert!(check(&text, Server("https://a.test".into())).is_err());
    }

    #[test]
    fn an_update_can_not_reinterpret_a_value() {
        let setting =
            |kind| Setting { id: "a".into(), name: "A".into(), description: String::new(), kind };
        let saved = |value| SettingValues::from([("a".into(), value)]);
        let text = saved(SettingValue::Text("https://192.0.2.1".into()));
        assert_eq!(values(&[setting(SettingKind::Server)], &text), SettingValues::new());
        let limits = |max| SettingKind::Number(NumberSetting { default: 5, min: 1, max });
        let number = saved(SettingValue::Number(9));
        assert_eq!(value(&setting(limits(10)), &number), Some(SettingValue::Number(9)));
        assert_eq!(value(&setting(limits(8)), &number), Some(SettingValue::Number(5)));
        assert_eq!(values(&[], &number), SettingValues::new());
    }

    #[test]
    fn is_saved_with_its_kind() {
        let value = SettingValue::Server("https://a.test".into());
        assert_eq!(serde_json::to_string(&value).unwrap(), r#"{"server":"https://a.test"}"#);
    }
}
