//! Correcting the colors of videos, on desktops that would show them wrong.
//!
//! See "SDR colors in DMA-BUF" in `docs/video.md`.

use curiosa_core::{Settings, l10n};
use curiosa_video::ColorSupport;
use iced::widget::{column, container};
use iced::{Task, padding};

use crate::power::{self, Mode};
use crate::settings::{setting_that, switch};
use crate::{Element, Message};

/// Finds out whether the desktop needs it. The tests of the app have their own.
pub type FindOut = fn() -> Option<ColorSupport>;

/// The keys in the settings. Only what differs from the start is saved.
const OFF: &str = "wrong_colors";
const NOT_PAUSED_SAVING: &str = "correct_colors_while_saving";
const PAUSED_ON_BATTERY: &str = "wrong_colors_on_battery";

/// A switch of the settings.
#[derive(Debug, Clone, Copy)]
pub enum Switch {
    Correct,
    PauseSaving,
    PauseOnBattery,
}

impl Switch {
    fn is_on(self, settings: &Settings) -> bool {
        match self {
            Self::Correct => !settings.has(OFF),
            Self::PauseSaving => !settings.has(NOT_PAUSED_SAVING),
            Self::PauseOnBattery => settings.has(PAUSED_ON_BATTERY),
        }
    }

    pub fn set(self, settings: &mut Settings, on: bool) {
        match self {
            Self::Correct => settings.put(OFF, !on),
            Self::PauseSaving => settings.put(NOT_PAUSED_SAVING, !on),
            Self::PauseOnBattery => settings.put(PAUSED_ON_BATTERY, on),
        }
    }
}

/// Asks the desktop. It can take a moment.
pub fn find_out(find_out: FindOut) -> Task<Message> {
    Task::future(async move {
        let support = tokio::task::spawn_blocking(find_out).await.ok().flatten();
        log::info!("colors of HD videos on this desktop: {support:?}");
        Message::ColorSupport(support)
    })
}

/// Whether to correct the next video. The video library still leaves it out where nothing needs it.
pub fn corrects(settings: &Settings) -> bool {
    let corrects = corrects_with(settings, power::mode(), power::on_battery());
    log::info!("correct the colors, if this desktop needs it: {corrects}");
    corrects
}

fn corrects_with(settings: &Settings, mode: Mode, on_battery: Option<bool>) -> bool {
    let saves = mode == Mode::Saving && Switch::PauseSaving.is_on(settings);
    let spares = on_battery == Some(true) && Switch::PauseOnBattery.is_on(settings);
    Switch::Correct.is_on(settings) && !saves && !spares
}

/// The settings for it, unless the desktop shows the colors right, or nothing can correct them.
pub fn view<'a>(settings: &Settings, support: Option<ColorSupport>) -> Option<Element<'a>> {
    if support != Some(ColorSupport::Convertible) {
        return None;
    }
    let row = |which: Switch, title: String, details: String, works: bool| {
        let on = works && which.is_on(settings);
        let change = move |on| Message::Settings(crate::settings::Message::Colors(which, on));
        setting_that(works, title, details, switch(on, works, change))
    };
    let correct =
        row(Switch::Correct, l10n().setting_colors(), l10n().setting_colors_details(), true);
    let pauses = Switch::Correct.is_on(settings).then(|| {
        let has_mode = power::mode() != Mode::Unknown;
        let has_battery = power::on_battery().is_some();
        let saving = if has_mode {
            l10n().setting_colors_saving_details()
        } else {
            l10n().setting_colors_saving_missing()
        };
        let battery = if has_battery {
            l10n().setting_colors_battery_details()
        } else {
            l10n().setting_colors_battery_missing()
        };
        let pauses = column![
            row(Switch::PauseSaving, l10n().setting_colors_saving(), saving, has_mode),
            row(Switch::PauseOnBattery, l10n().setting_colors_battery(), battery, has_battery),
        ];
        container(pauses).padding(padding::left(28))
    });
    Some(column![correct, pauses].into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_only_when_someone_wants_that() {
        let mut settings = Settings::default();
        assert!(corrects_with(&settings, Mode::Unknown, None));
        assert!(corrects_with(&settings, Mode::Other, Some(true)));
        assert!(!corrects_with(&settings, Mode::Saving, Some(false)));

        Switch::PauseSaving.set(&mut settings, false);
        assert!(corrects_with(&settings, Mode::Saving, Some(true)));

        Switch::PauseOnBattery.set(&mut settings, true);
        assert!(!corrects_with(&settings, Mode::Other, Some(true)));
        assert!(corrects_with(&settings, Mode::Other, Some(false)));

        Switch::Correct.set(&mut settings, false);
        assert!(!corrects_with(&settings, Mode::Other, Some(false)));
    }
}
