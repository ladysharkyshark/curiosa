use std::fmt;

use crate::bindings::curiosa::plugin::settings;
use crate::{ChoiceSetting, NumberSetting, Setting, SettingKind, SettingOption, SettingValue};

/// What someone can change about a plugin. The app makes a page from it, and only takes values that
/// fit, so a plugin never has to check them.
///
/// ```
/// use curiosa_plugin::*;
///
/// #[derive(Settings)]
/// struct Options {
///     /// Where your library runs, such as https://library.example.com:8443
///     #[setting(name = "Server")]
///     server: Server,
///     /// Lists leave out what you watched already.
///     hide_watched: bool,
///     #[setting(default = 24, min = 10, max = 100)]
///     videos_per_page: u32,
///     order: Order,
/// }
///
/// #[derive(Choice, Clone, Default, PartialEq)]
/// enum Order {
///     #[default]
///     #[choice(name = "Newest first")]
///     Newest,
///     MostViewed,
/// }
///
/// let [server, hide_watched, ..] = &Options::describe()[..] else { panic!() };
/// assert_eq!((server.id.as_str(), server.name.as_str()), ("server", "Server"));
/// assert_eq!(hide_watched.name, "Hide watched");
/// assert_eq!(hide_watched.description, "Lists leave out what you watched already.");
/// ```
///
/// Set [`Plugin::Settings`](crate::Plugin::Settings) to the struct, and call
/// [`Plugin::settings`](crate::Plugin::settings) for the values.
///
/// The documentation of a field is the explanation in the app. `#[setting(…)]` takes a `name`, a
/// `default`, and `min` and `max` for numbers. Without them, the name is made from the field, and the
/// default is the one of the type.
///
/// | Type | In the app |
/// |---|---|
/// | `bool` | A switch |
/// | `u32` | A field for a number |
/// | `String` | A field for a line of text |
/// | An enum with `#[derive(Choice)]` | A list to pick from |
/// | [`Server`] | A field for an address, which the plugin may then connect to |
///
/// The names of fields and variants are also how values are saved. After renaming one, or giving it
/// another type, it has its default again.
///
/// Don't use settings for passwords and the like: the app doesn't treat them as secrets. For logins,
/// there is [`Info::token_page`](crate::Info::token_page).
pub trait Settings: Sized {
    /// What there is to set.
    fn describe() -> Vec<Setting>;

    /// The values now.
    fn read() -> Self;
}

/// For plugins without settings.
impl Settings for () {
    fn describe() -> Vec<Setting> {
        vec![]
    }

    fn read() -> Self {}
}

/// The type of a field in [`Settings`].
pub trait SettingType: Sized {
    /// How the app shows it.
    fn kind(limits: Limits<Self>) -> SettingKind;

    /// `None` if it is a value of another type.
    fn read(value: SettingValue) -> Option<Self>;
}

/// What `#[setting(…)]` says about a field, apart from its name.
#[derive(Debug, Clone, Copy)]
pub struct Limits<T> {
    /// The value until someone changes it.
    pub default: Option<T>,
    /// Only for numbers.
    pub min: Option<T>,
    /// Only for numbers.
    pub max: Option<T>,
}

impl SettingType for bool {
    fn kind(limits: Limits<Self>) -> SettingKind {
        SettingKind::Toggle(limits.default.unwrap_or_default())
    }

    fn read(value: SettingValue) -> Option<Self> {
        if let SettingValue::Toggle(on) = value { Some(on) } else { None }
    }
}

impl SettingType for u32 {
    fn kind(limits: Limits<Self>) -> SettingKind {
        let (min, max) = (limits.min.unwrap_or(0), limits.max.unwrap_or(u32::MAX));
        SettingKind::Number(NumberSetting { default: limits.default.unwrap_or(min), min, max })
    }

    fn read(value: SettingValue) -> Option<Self> {
        if let SettingValue::Number(number) = value { Some(number) } else { None }
    }
}

impl SettingType for String {
    fn kind(limits: Limits<Self>) -> SettingKind {
        SettingKind::Text(limits.default.unwrap_or_default())
    }

    fn read(value: SettingValue) -> Option<Self> {
        if let SettingValue::Text(text) = value { Some(text) } else { None }
    }
}

/// The address of someone's own server, such as `https://example.com` or `https://192.0.2.1:8443`. It
/// never has a path or a slash at the end, so `format!("{server}/videos")` is an address on it.
///
/// Only the person can enter it. The plugin may then connect to exactly this server, and get pictures
/// and streams from it, in addition to the hosts in [`Info`](crate::Info). Until then, the app only
/// calls [`Plugin::info`](crate::Plugin::info). A plugin can have one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server(String);

impl Server {
    /// For tests.
    pub fn new(address: impl Into<String>) -> Self {
        Self(address.into())
    }

    /// The address.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl SettingType for Server {
    fn kind(_: Limits<Self>) -> SettingKind {
        SettingKind::Server
    }

    fn read(value: SettingValue) -> Option<Self> {
        if let SettingValue::Server(address) = value { Some(Self(address)) } else { None }
    }
}

/// An enum that is a list to pick from. Use `#[derive(Choice)]`, see [`Settings`].
pub trait Choice: Clone + Default + PartialEq + 'static {
    /// Every variant, with its ID and its name.
    const ALL: &'static [(Self, &'static str, &'static str)];
}

#[doc(hidden)]
pub fn choice_kind<T: Choice>(limits: Limits<T>) -> SettingKind {
    let default = limits.default.unwrap_or_default();
    let default = T::ALL.iter().find(|(choice, ..)| *choice == default);
    let option =
        |(_, id, name): &(T, &str, &str)| SettingOption { id: (*id).into(), name: (*name).into() };
    SettingKind::Choice(ChoiceSetting {
        default: default.map_or_else(String::new, |(_, id, _)| (*id).into()),
        options: T::ALL.iter().map(option).collect(),
    })
}

#[doc(hidden)]
pub fn read_choice<T: Choice>(value: SettingValue) -> Option<T> {
    let SettingValue::Choice(chosen) = value else { return None };
    T::ALL.iter().find(|(_, id, _)| *id == chosen).map(|(choice, ..)| choice.clone())
}

#[doc(hidden)]
pub fn read_setting<T: SettingType>(id: &str) -> T {
    match settings::get(id).and_then(T::read) {
        Some(value) => value,
        // The core knows all settings from `info`, and only gives values that fit.
        None => panic!("the setting {id} has no value: `Plugin::info` can't use settings"),
    }
}
