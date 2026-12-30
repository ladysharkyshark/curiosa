//! Text for the pages that doesn't depend on anything. All of it is from the Fluent files of the core.

use curiosa_core::{l10n, project};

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
    about: l10n().about(),
    about_details: l10n().about_details(),
    account: l10n().account(),
    add: l10n().add(),
    add_site: l10n().add_site(),
    add_to_playlist: l10n().add_to_playlist(),
    address_unknown: l10n().address_unknown(),
    back: l10n().back(),
    backup: l10n().backup(),
    cancel: l10n().cancel(),
    cant_start: l10n().cant_start(),
    change: l10n().change(),
    check_now: l10n().check_now(),
    checking: l10n().checking(),
    chosen: l10n().chosen(),
    clear: l10n().clear(),
    clear_filters: l10n().clear_filters(),
    close: l10n().close(),
    comments: l10n().comments(),
    continue_history: l10n().continue_history(),
    continue_watching: l10n().continue_watching(),
    copy_subscriptions: l10n().copy_subscriptions(),
    create: l10n().create(),
    delete_ask: l10n().delete_ask(),
    delete_download_question: l10n().delete_download_question(),
    delete_everything: l10n().delete_everything(),
    delete_everything_question: l10n().delete_everything_question(),
    delete_file: l10n().delete_file(),
    delete_history: l10n().delete_history(),
    delete_history_question: l10n().delete_history_question(),
    delete_playlist: l10n().delete_playlist(),
    delete_playlist_question: l10n().delete_playlist_question(),
    delete_shorts_history: l10n().delete_shorts_history(),
    delete_shorts_history_question: l10n().delete_shorts_history_question(),
    download: l10n().download(),
    download_all: l10n().download_all(),
    downloads: l10n().downloads(),
    downloads_empty: l10n().downloads_empty(),
    downloads_finished: l10n().downloads_finished(),
    downloads_on_phone: l10n().downloads_on_phone(),
    downloads_queue: l10n().downloads_queue(),
    drag_handle: l10n().drag_handle(),
    drag_handle_down: l10n().drag_handle_down(),
    drag_handle_up: l10n().drag_handle_up(),
    export: l10n().export(),
    export_details: l10n().export_details(),
    export_done: l10n().export_done(),
    favorites: l10n().favorites(),
    favorites_from: l10n().favorites_from(),
    find_niches: l10n().find_niches(),
    follow: l10n().follow(),
    following: l10n().following(),
    fullscreen: l10n().fullscreen(),
    go_incognito: l10n().go_incognito(),
    hide_controls: l10n().hide_controls(),
    hide_options: l10n().hide_options(),
    history: l10n().history(),
    history_empty: l10n().history_empty(),
    history_nothing_found: l10n().history_nothing_found(),
    history_paused: l10n().history_paused(),
    home: l10n().home(),
    im_logged_in: l10n().im_logged_in(),
    import: l10n().import(),
    import_details: l10n().import_details(),
    in_lists: l10n().in_lists(),
    incognito: l10n().incognito(),
    incognito_changes: l10n().incognito_changes(),
    incognito_details: l10n().incognito_details(),
    incognito_leave: l10n().incognito_leave(),
    incognito_site: l10n().incognito_site(),
    install: l10n().install(),
    leave_fullscreen: l10n().leave_fullscreen(),
    library: l10n().library(),
    licenses: l10n().licenses(),
    licenses_details: l10n().licenses_details(),
    like: l10n().like(),
    liked: l10n().liked(),
    loading: l10n().loading(),
    lock_needs_screen_lock: l10n().lock_needs_screen_lock(),
    lock_on_phone: l10n().lock_on_phone(),
    log: l10n().log(),
    log_details: l10n().log_details(),
    log_in: l10n().log_in(),
    log_in_above: l10n().log_in_above(),
    log_out: l10n().log_out(),
    log_share: l10n().log_share(),
    make_smaller: l10n().make_smaller(),
    make_token: l10n().make_token(),
    mark_ai: l10n().mark_ai(),
    mark_all_seen: l10n().mark_all_seen(),
    mark_uploader_ai: l10n().mark_uploader_ai(),
    mute: l10n().mute(),
    mute_off: l10n().mute_off(),
    new_playlist: l10n().new_playlist(),
    new_videos_appear: l10n().new_videos_appear(),
    newest: l10n().newest(),
    news: l10n().news(),
    news_details: l10n().news_details(),
    next_video: l10n().next_video(),
    niches: l10n().niches(),
    niches_of_short: l10n().niches_of_short(),
    no_browser_app: l10n().no_browser_app(),
    no_niches_followed: l10n().no_niches_followed(),
    no_other_sites: l10n().no_other_sites(),
    no_repos: l10n().no_repos(),
    no_statistics: l10n().no_statistics(),
    no_subscriptions: l10n().no_subscriptions(),
    no_update: l10n().no_update(),
    not_ai: l10n().not_ai(),
    off: l10n().off(),
    open_links: l10n().open_links(),
    open_links_details: l10n().open_links_details(),
    paste_token: l10n().paste_token(),
    pause: l10n().pause(),
    pause_all: l10n().pause_all(),
    pause_history: l10n().pause_history(),
    play: l10n().play(),
    play_all: l10n().play_all(),
    play_preview: l10n().play_preview(),
    playback: l10n().playback(),
    player_menu: l10n().player_menu(),
    playlist_button: l10n().playlist_button(),
    playlist_drag: l10n().playlist_drag(),
    playlist_empty: l10n().playlist_empty(),
    playlist_name: l10n().playlist_name(),
    playlists: l10n().playlists(),
    plugin: l10n().plugin(),
    plugins_from: l10n().plugins_from(),
    popular: l10n().popular(),
    position: l10n().position(),
    previews_on_phone: l10n().previews_on_phone(),
    privacy: l10n().privacy(),
    quality: l10n().quality(),
    recommended: l10n().recommended(),
    related: l10n().related(),
    remove: l10n().remove(),
    remove_from_history: l10n().remove_from_history(),
    rename: l10n().rename(),
    repo_address: l10n().repo_address(),
    repo_warning: l10n().repo_warning(),
    report_problem: l10n().report_problem(),
    report_problem_details: l10n().report_problem_details(),
    report_security: l10n().report_security(),
    report_security_details: l10n().report_security_details(),
    resume: l10n().resume(),
    resume_all: l10n().resume_all(),
    save: l10n().save(),
    save_copy: l10n().save_copy(),
    save_copy_done: l10n().save_copy_done(),
    save_copy_failed: l10n().save_copy_failed(),
    search: l10n().search(),
    search_hint: l10n().search_hint(),
    search_history: l10n().search_history(),
    search_niches: l10n().search_niches(),
    see_popular: l10n().see_popular(),
    seen: l10n().seen(),
    send_subscriptions_details: l10n().send_subscriptions_details(),
    setting_at_once: l10n().setting_at_once(),
    setting_delete: l10n().setting_delete(),
    setting_delete_details: l10n().setting_delete_details(),
    setting_download_quality: l10n().setting_download_quality(),
    setting_hide_ai: l10n().setting_hide_ai(),
    setting_hide_ai_details: l10n().setting_hide_ai_details(),
    setting_lock: l10n().setting_lock(),
    setting_previews: l10n().setting_previews(),
    setting_quality: l10n().setting_quality(),
    setting_remember: l10n().setting_remember(),
    setting_remember_details: l10n().setting_remember_details(),
    setting_start_incognito: l10n().setting_start_incognito(),
    setting_start_incognito_details: l10n().setting_start_incognito_details(),
    settings: l10n().settings(),
    share: l10n().share(),
    share_less: l10n().share_less(),
    share_more: l10n().share_more(),
    share_normal: l10n().share_normal(),
    short_more: l10n().short_more(),
    shorts: l10n().shorts(),
    shorts_history_empty: l10n().shorts_history_empty(),
    show_all: l10n().show_all(),
    show_controls: l10n().show_controls(),
    show_hidden: l10n().show_hidden(),
    show_its_videos: l10n().show_its_videos(),
    show_its_videos_details: l10n().show_its_videos_details(),
    show_less: l10n().show_less(),
    show_options: l10n().show_options(),
    show_video: l10n().show_video(),
    shuffle: l10n().shuffle(),
    sites: l10n().sites(),
    something_wrong: l10n().something_wrong(),
    source_code: l10n().source_code(),
    source_code_details: l10n().source_code_details(),
    speed: l10n().speed(),
    start_over: l10n().start_over(),
    subscribe: l10n().subscribe(),
    subscribed: l10n().subscribed(),
    subscriptions: l10n().subscriptions(),
    subscriptions_on_phone: l10n().subscriptions_on_phone(),
    subtitles: l10n().subtitles(),
    ten_seconds_back: l10n().ten_seconds_back(),
    ten_seconds_forward: l10n().ten_seconds_forward(),
    token: l10n().token(),
    try_again: l10n().try_again(),
    unlock: l10n().unlock(),
    update: l10n().update(),
    uploader_not_ai: l10n().uploader_not_ai(),
    version: l10n().version(),
    video: l10n().video(),
    videos: l10n().videos(),
    videos_from_details: l10n().videos_from_details(),
    watch_anyway: l10n().watch_anyway(),
    watched: l10n().watched(),
    webview_too_old: l10n().webview_too_old(),
    welcome_adults: l10n().welcome_adults(),
    welcome_adults_details: l10n().welcome_adults_details(),
    welcome_go_on: l10n().welcome_go_on(),
    welcome_later: l10n().welcome_later(),
    welcome_leave: l10n().welcome_leave(),
}

/// What an automatic quality with this name is called while it plays this height.
#[uniffi::export]
pub fn automatic_now(name: String, height: u32) -> String {
    l10n().automatic_now(name.as_str(), height)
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

/// The title of the notification while downloads run.
#[uniffi::export]
pub fn downloads_running(count: u32) -> String {
    l10n().downloads_running(count)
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

/// Where Curiosa is on the web.
#[derive(Clone, Debug, uniffi::Record)]
#[allow(missing_docs, reason = "the core says it")]
pub struct Links {
    pub source: String,
    pub news: String,
    pub problem: String,
    pub security: String,
}

/// The addresses for the page about Curiosa.
#[uniffi::export]
pub fn links() -> Links {
    Links {
        source: project::SOURCE.into(),
        news: project::NEWS.into(),
        problem: project::PROBLEM.into(),
        security: project::SECURITY.into(),
    }
}

/// Which version this is, in words.
#[uniffi::export]
pub fn version_words(version: &str) -> String {
    l10n().about_version(version)
}
