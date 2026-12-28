//! The page of one site in the settings: what someone can change about its plugin, their account, and
//! the plugin itself.

use std::collections::HashMap;
use std::fmt;

use curiosa_core::types::{Features, SettingKind, SettingOption};
use curiosa_core::{Core, PluginSetting, SettingError, SettingValue, Share};
use iced::widget::{column, container, pick_list, row, space, text, text_input};
use iced::{Center, Fill, padding};

use crate::accounts::Accounts;
use crate::plugins::Plugins;
use crate::settings::{setting, switch, toggle};
use crate::{Element, look, reach, settings, watch, words};

/// Every message names the site first.
#[derive(Debug, Clone)]
pub enum Message {
    /// Changes the setting with this ID.
    Set(String, String, SettingValue),
    /// Someone types a value.
    Type(String, String, String),
    /// Uses what someone typed.
    Save(String, String),
    /// How many places the site gets in lists.
    Share(String, Share),
    /// Whether to tell the site what someone watches.
    SendWatched(String, bool),
    /// Whether to tell the site what someone likes.
    SendLikes(String, bool),
}

/// What someone is typing. This is not part of a page, so it stays when they look something up.
#[derive(Default)]
pub struct Options {
    /// By the site and the setting. Without those that are saved.
    typed: HashMap<(String, String), String>,
    /// Why a value was refused, and for which setting.
    problem: Option<((String, String), String)>,
}

impl Options {
    /// Returns whether the lists have to be loaded again, because the site can show something else.
    pub fn update(&mut self, message: Message, core: &Core) -> bool {
        match message {
            Message::Set(site, id, value) => self.set(core, (site, id), Some(value)),
            Message::Type(site, id, words) => {
                self.problem = None;
                self.typed.insert((site, id), words);
                false
            }
            Message::Save(site, id) => {
                let settings = core.plugin_settings(&site);
                let setting = settings.into_iter().find(|setting| setting.setting.id == id);
                let place = (site, id);
                let (Some(setting), Some(typed)) = (setting, self.typed.get(&place)) else {
                    return false;
                };
                match read(&setting.setting.kind, typed) {
                    Ok(value) => self.set(core, place, value),
                    Err(error) => {
                        self.problem = Some((place, words::setting_error(&error)));
                        false
                    }
                }
            }
            Message::Share(site, share) => {
                watch::log_problem(core.library().change_settings(|settings| match share {
                    Share::Normal => drop(settings.shares.remove(&site)),
                    share => drop(settings.shares.insert(site, share)),
                }));
                true
            }
            Message::SendWatched(site, on) => {
                watch::log_problem(core.library().change_settings(|settings| {
                    toggle(&mut settings.send_watched, &site, on);
                }));
                false
            }
            Message::SendLikes(site, on) => {
                watch::log_problem(core.library().change_settings(|settings| {
                    toggle(&mut settings.send_favourites, &site, on);
                }));
                false
            }
        }
    }

    fn set(&mut self, core: &Core, place: (String, String), value: Option<SettingValue>) -> bool {
        match core.change_plugin_setting(&place.0, &place.1, value) {
            Ok(()) => {
                self.typed.remove(&place);
                self.problem = None;
                true
            }
            Err(error) => {
                self.problem = Some((place, words::setting_error(&error)));
                false
            }
        }
    }

    fn setting<'a>(&'a self, core: &Core, site: &str, about: PluginSetting) -> Element<'a> {
        let PluginSetting { setting: about, value } = about;
        let place = (site.to_owned(), about.id.clone());
        let set = {
            let place = place.clone();
            move |value| message(Message::Set(place.0.clone(), place.1.clone(), value))
        };
        let problem = self.problem.as_ref().filter(|(other, _)| *other == place);
        let problem = problem.map(|(_, why)| text(why).style(text::warning));
        let now = match (&about.kind, value) {
            (_, Some(SettingValue::Toggle(on))) => {
                let control = switch(on, true, move |on| set(SettingValue::Toggle(on)));
                return column![setting(about.name, about.description, control), problem].into();
            }
            (SettingKind::Choice(choice), Some(SettingValue::Choice(id))) => {
                let options: Vec<_> = choice.options.iter().cloned().map(Choice).collect();
                let chosen = options.iter().find(|option| option.0.id == id).cloned();
                let list = pick_list(options, chosen, move |option| {
                    set(SettingValue::Choice(option.0.id))
                });
                let list = list.font(look::BOLD).padding([10, 14]);
                let list = list.style(look::choices).menu_style(look::menu);
                return column![setting(about.name, about.description, list), problem].into();
            }
            (_, Some(SettingValue::Number(number))) => number.to_string(),
            (_, Some(SettingValue::Text(text) | SettingValue::Server(text))) => text,
            _ => String::new(),
        };

        let typed = self.typed.get(&place);
        let changed = typed.is_some_and(|typed| *typed != now);
        let (hint, note) = match &about.kind {
            SettingKind::Server => {
                let out = changed && !now.is_empty() && core.is_logged_in(site);
                ("https://", out.then_some("Another server logs you out."))
            }
            _ => ("", None),
        };
        let save = message(Message::Save(place.0.clone(), place.1.clone()));
        let words = typed.unwrap_or(&now);
        let field = field(hint, words, false)
            .on_submit(save.clone())
            .on_input(move |words| message(Message::Type(place.0.clone(), place.1.clone(), words)));
        let button = changed.then(|| {
            reach::button(look::filled("Save", look::BOLD).style(look::primary), Some(save))
        });
        if matches!(about.kind, SettingKind::Number(_)) {
            let field = boxed(field).width(120);
            // Something is always before the field. It would lose the focus if it moved up.
            let control = row![button.unwrap_or_else(|| space().into()), field].spacing(8);
            return column![setting(about.name, about.description, control), problem].into();
        }
        let title = text(about.name).size(17).font(look::BOLD);
        let details =
            (!about.description.is_empty()).then(|| text(about.description).style(text::secondary));
        let field = row![boxed(field).width(Fill), button].spacing(8);
        let below = problem.or_else(|| note.map(text));
        column![column![title, details], field, below].spacing(6).padding([12, 0]).into()
    }
}

/// What someone typed, as a value. An empty address removes the server.
fn read(kind: &SettingKind, typed: &str) -> Result<Option<SettingValue>, SettingError> {
    Ok(Some(match kind {
        SettingKind::Number(limits) => {
            let error = SettingError::Number { min: limits.min, max: limits.max };
            SettingValue::Number(typed.trim().parse().map_err(|_| error)?)
        }
        SettingKind::Server if typed.trim().is_empty() => return Ok(None),
        SettingKind::Server => SettingValue::Server(typed.into()),
        _ => SettingValue::Text(typed.into()),
    }))
}

/// An option of a setting, for the list to pick from.
#[derive(Debug, Clone, PartialEq)]
struct Choice(SettingOption);

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.name)
    }
}

/// How many places a site gets, for the list to pick from.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Places(Share);

impl fmt::Display for Places {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Share::Less => "Less",
            Share::Normal => "Normal",
            Share::More => "More",
        })
    }
}

fn places<'a>(core: &Core, id: &str, name: &str) -> Element<'a> {
    let now = core.library().settings().shares.get(id).copied().unwrap_or_default();
    let site = id.to_owned();
    let options = [Share::Less, Share::Normal, Share::More].map(Places);
    let list = pick_list(options, Some(Places(now)), move |share| {
        message(Message::Share(site.clone(), share.0))
    });
    let list = list.font(look::BOLD).padding([10, 14]);
    let list = list.style(look::choices).menu_style(look::menu);
    let details = "In lists with other sites. Normal depends on how many videos the site has";
    setting(format!("Videos from {name}"), details, list)
}

type Field<'a> = iced::widget::TextInput<'a, crate::Message, iced::Theme, curiosa_video::Renderer>;

/// A field for a line of text, to be put in a [`boxed`].
pub fn field<'a>(hint: &str, words: &str, secret: bool) -> Field<'a> {
    text_input(hint, words).secure(secret).size(17).padding([0, 16]).style(look::field)
}

pub fn boxed(
    field: Field<'_>,
) -> container::Container<'_, crate::Message, iced::Theme, curiosa_video::Renderer> {
    container(field).center_y(look::HEIGHT).style(look::panel)
}

pub fn view<'a>(
    width: f32,
    core: &'a Core,
    id: &str,
    options: &'a Options,
    accounts: &'a Accounts,
    plugins: &'a Plugins,
) -> Element<'a> {
    let back = look::action(look::Icon::Back, "All sites");
    let back = reach::button(back, Some(settings::open(None)));
    let name = core.site_name(id);
    let title = look::heading(name.clone(), 26.0);
    let settings = core.plugin_settings(id);
    let settings = settings.into_iter().map(|setting| options.setting(core, id, setting));
    let places = core.site(id).map(|_| places(core, id, &name));
    let settings =
        column![look::heading("Settings", 22.0), column(settings).push(places)].spacing(4);
    let account = core.site(id).map(|site| {
        let features = site.info().features;
        let on = core.library().settings();
        let logged_in = core.is_logged_in(id);
        let send =
            |feature, title: String, details, on: &[String], change: fn(String, bool) -> _| {
                let site = id.to_owned();
                (logged_in && features.contains(feature)).then(|| {
                    let on = on.contains(&site);
                    let change = move |on| message(change(site.clone(), on));
                    setting(title, details, switch(on, true, change))
                })
            };
        let watched = send(
            Features::REPORT_WATCHED,
            format!("Tell {name} what I watch"),
            "It then knows where you stopped. Nothing is sent while you're incognito",
            &on.send_watched,
            Message::SendWatched,
        );
        let likes = send(
            Features::SET_FAVOURITE,
            format!("Send my likes to {name}"),
            "They are also saved in your account there. Nothing is sent while you're incognito",
            &on.send_favourites,
            Message::SendLikes,
        );
        column![look::heading("Account", 22.0), accounts.view(core, site.info()), watched, likes]
            .spacing(8)
    });
    let plugin = plugins.plugin(width, core, id);
    let sections = column![].push(settings).push(account).push(plugin).spacing(28);
    column![row![back, title].spacing(20).align_y(Center), sections]
        .spacing(14)
        .padding(padding::bottom(26))
        .into()
}

fn message(message: Message) -> crate::Message {
    crate::Message::Site(message)
}

#[cfg(test)]
mod tests {
    use curiosa_core::types::NumberSetting;

    use super::*;

    #[test]
    fn reads_what_someone_typed() {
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
}
