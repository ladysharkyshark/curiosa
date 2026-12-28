//! Text for the pages that doesn't depend on anything. All of it is from the Fluent files of the core.

use curiosa_core::l10n;

macro_rules! labels {
    ($($name:ident: $text:expr,)*) => {
        /// The text of buttons, headings and descriptions. Kotlin reads it once.
        #[derive(Clone, Debug, uniffi::Record)]
        #[allow(missing_docs, reason = "their names say it")]
        pub struct Labels {
            $(pub $name: String,)*
        }

        /// All labels.
        #[uniffi::export]
        pub fn labels() -> Labels {
            Labels { $($name: $text,)* }
        }
    };
}

labels! {
    back: l10n().back(),
    cancel: l10n().cancel(),
    cant_start: l10n().cant_start(),
    change: l10n().change(),
    chosen: l10n().chosen(),
    clear: l10n().clear(),
    close: l10n().close(),
    comments: l10n().comments(),
    delete_ask: l10n().delete_ask(),
    delete_history: l10n().delete_history(),
    delete_history_question: l10n().delete_history_question(),
    fullscreen: l10n().fullscreen(),
    hide_controls: l10n().hide_controls(),
    history: l10n().history(),
    history_empty: l10n().history_empty(),
    history_nothing_found: l10n().history_nothing_found(),
    home: l10n().home(),
    leave_fullscreen: l10n().leave_fullscreen(),
    log: l10n().log(),
    log_details: l10n().log_details(),
    log_share: l10n().log_share(),
    make_smaller: l10n().make_smaller(),
    mark_ai: l10n().mark_ai(),
    mark_uploader_ai: l10n().mark_uploader_ai(),
    mixed_lists: l10n().mixed_lists(),
    mixed_lists_details: l10n().mixed_lists_details(),
    newest: l10n().newest(),
    not_ai: l10n().not_ai(),
    off: l10n().off(),
    pause: l10n().pause(),
    play: l10n().play(),
    playback: l10n().playback(),
    player_menu: l10n().player_menu(),
    popular: l10n().popular(),
    position: l10n().position(),
    quality: l10n().quality(),
    recommended: l10n().recommended(),
    related: l10n().related(),
    remove_from_history: l10n().remove_from_history(),
    search: l10n().search(),
    search_hint: l10n().search_hint(),
    search_history: l10n().search_history(),
    setting_hide_ai: l10n().setting_hide_ai(),
    setting_hide_ai_details: l10n().setting_hide_ai_details(),
    setting_quality: l10n().setting_quality(),
    setting_remember: l10n().setting_remember(),
    setting_remember_details: l10n().setting_remember_details(),
    settings: l10n().settings(),
    share: l10n().share(),
    share_less: l10n().share_less(),
    share_more: l10n().share_more(),
    share_normal: l10n().share_normal(),
    show_all: l10n().show_all(),
    show_controls: l10n().show_controls(),
    show_hidden: l10n().show_hidden(),
    show_less: l10n().show_less(),
    show_video: l10n().show_video(),
    sites: l10n().sites(),
    something_wrong: l10n().something_wrong(),
    speed: l10n().speed(),
    subtitles: l10n().subtitles(),
    ten_seconds_back: l10n().ten_seconds_back(),
    ten_seconds_forward: l10n().ten_seconds_forward(),
    try_again: l10n().try_again(),
    uploader_not_ai: l10n().uploader_not_ai(),
    video: l10n().video(),
    watch_anyway: l10n().watch_anyway(),
    watched: l10n().watched(),
}

/// What a quality is called in the settings. `None` chooses it automatically.
#[uniffi::export]
pub fn quality_name(height: Option<u32>) -> String {
    height.map_or_else(|| l10n().automatic(), |height| l10n().height(height))
}

/// What a speed is called, such as `1.5×`.
#[uniffi::export]
pub fn speed_name(speed: f32) -> String {
    l10n().speed_times(speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_choices() {
        assert_eq!(quality_name(None), "Automatic");
        assert_eq!(quality_name(Some(720)), "720p");
        assert_eq!([0.75, 1.0, 1.5].map(speed_name), ["0.75×", "1×", "1.5×"]);
    }
}
