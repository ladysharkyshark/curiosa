//! Turns data into words for people, so that all apps say the same. The texts are from [`l10n`].

use std::time::Duration;

use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;

mod plugins;
mod welcome;

pub use plugins::{
    about_offer, about_repo, about_site, bare, before_install, plugin_connects, plugin_source,
    repo_name, waiting_update,
};
pub use welcome::{WelcomeSite, welcome_sites};

use crate::http::OFFLINE;
use crate::types::{self, Comment, Niche, Timestamp, VideoItem};
use crate::{
    AddressError, Blocked, CallError, Copied, Core, Criterion, Download, DownloadState, Feed,
    FeedState, IndexError, LoadError, Look, NicheList, PluginError, Progress, RepoError,
    SettingError, What, l10n,
};

/// Says that a site has no recommendations without a login.
pub fn recommends_with_login(site: &str) -> String {
    l10n().recommends_with_login(site)
}

/// Says that a list hides videos that were made with AI, or nothing if it hides none.
pub fn hidden_ai(count: usize) -> Option<String> {
    (count > 0).then(|| l10n().hidden_ai(count))
}

/// `a, b, and c`.
pub fn and(names: &[impl AsRef<str>]) -> String {
    join(
        names,
        |first, last| l10n().and_two(first, last),
        |start, last| l10n().and_more(start, last),
    )
}

/// `a, b, or c`.
pub fn or(names: &[impl AsRef<str>]) -> String {
    join(names, |first, last| l10n().or_two(first, last), |start, last| l10n().or_more(start, last))
}

fn join(
    names: &[impl AsRef<str>],
    two: impl Fn(&str, &str) -> String,
    more: impl Fn(&str, &str) -> String,
) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().into(),
        [first, last] => two(first.as_ref(), last.as_ref()),
        [start @ .., last] => {
            let start: Vec<_> = start.iter().map(AsRef::as_ref).collect();
            more(&start.join(", "), last.as_ref())
        }
    }
}

/// What is at the end of a list, such as what it still loads or why it is empty. Can be nothing.
pub fn feed_end(core: &Core, feed: &Feed) -> String {
    let any = |test: fn(&FeedState) -> bool| feed.sites().any(|(_, state)| test(state));
    if feed.hides_creator() {
        String::new()
    } else if core.sites().is_empty() {
        l10n().no_sites()
    } else if feed.sites().next().is_none() {
        let off = core.library().settings().sites_off;
        let all_off = core.sites().iter().all(|site| off.contains(&site.info().id));
        match feed.what() {
            What::Favourites => l10n().log_in_for_favorites(),
            What::Shorts if !all_off => l10n().no_site_has_shorts(),
            What::Home(_) if !all_off => l10n().no_site_has_this(),
            _ => l10n().all_sites_off(),
        }
    } else if any(|state| matches!(state, FeedState::Loading)) {
        let loading = feed.sites().filter(|(_, state)| matches!(state, FeedState::Loading));
        let names: Vec<_> = loading.map(|(site, _)| core.site_name(site)).collect();
        l10n().loading_sites(and(&names))
    } else if feed.waits() {
        l10n().loading()
    } else if !feed.videos().is_empty() {
        l10n().that_is_everything()
    } else if feed.hidden() == 0 && any(|state| matches!(state, FeedState::End)) {
        l10n().nothing_found()
    } else {
        String::new()
    }
}

/// The same for a list of niches.
pub fn niches_end(core: &Core, list: &NicheList) -> String {
    let loading = list.sites().filter(|(_, state)| matches!(state, FeedState::Loading));
    let loading: Vec<_> = loading.map(|(site, _)| core.site_name(site)).collect();
    if list.sites().next().is_none() {
        l10n().no_site_has_niches()
    } else if !loading.is_empty() {
        l10n().loading_sites(and(&loading))
    } else if list.sites().any(|(_, state)| matches!(state, FeedState::More)) {
        l10n().loading()
    } else if !list.niches().is_empty() {
        l10n().that_is_everything()
    } else if list.sites().any(|(_, state)| matches!(state, FeedState::End)) {
        l10n().nothing_found()
    } else {
        String::new()
    }
}

/// Says which parts of a search a site can't do, if there are any. They are from
/// [`Search::missing`](crate::Search::missing).
pub fn missing(site: &str, criteria: &[Criterion]) -> Option<String> {
    let what = criteria.iter().map(|criterion| match criterion {
        Criterion::Sort => l10n().filter_missing_sort(),
        Criterion::Duration => l10n().filter_missing_length(),
        Criterion::Uploaded => l10n().filter_missing_uploaded(),
        Criterion::Height => l10n().filter_missing_quality(),
    });
    let what: Vec<_> = what.collect();
    (!what.is_empty()).then(|| l10n().filter_missing(site, or(&what)))
}

/// When someone wrote a comment, and how many like it. Can be nothing.
pub fn comment(comment: &Comment, now: Timestamp) -> String {
    let posted = comment.posted.map(|posted| ago(posted, now));
    let likes = comment.likes.filter(|likes| *likes != 0).map(|likes| l10n().likes(likes));
    posted.into_iter().chain(likes).collect::<Vec<_>>().join(", ")
}

/// For the button that shows the replies to a comment, or hides them if they are `open`.
pub fn replies(open: bool, count: usize) -> String {
    if open { l10n().hide_replies(count) } else { l10n().show_replies(count) }
}

/// How far someone watched a video, from 0 to 1 and in words.
pub fn watched(item: &VideoItem, progress: &Progress) -> (f32, String) {
    let length = item.duration.map(|seconds| Duration::from_secs(u64::from(seconds)));
    let position = progress.position;
    match length {
        _ if progress.finished => (1.0, l10n().watched()),
        Some(length) => (
            (position.as_secs_f32() / length.as_secs_f32().max(1.0)).min(1.0),
            l10n().position_of(time(position), time(length)),
        ),
        None => (0.0, time(position)),
    }
}

/// The day of a time where someone is, such as `Yesterday` or `December 19`.
pub fn day(at: Timestamp) -> String {
    let at = i64::try_from(at).ok().and_then(|at| jiff::Timestamp::from_second(at).ok());
    let at = at.unwrap_or_default().to_zoned_datetime(TimeZone::system()).date();
    day_from(at, ZonedDateTime::now().date())
}

fn day_from(day: Date, today: Date) -> String {
    let age = day.until(today).map_or(0, |span| span.get_days());
    let month = || l10n().month(day.month());
    match age {
        ..=0 => l10n().today(),
        1 => l10n().yesterday(),
        2..=6 => l10n().weekday(day.weekday().to_monday_one_offset()),
        _ if day.year() == today.year() => l10n().date(month(), day.day()),
        _ => l10n().date_with_year(month(), day.day(), day.year()),
    }
}

/// Why a player stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayProblem {
    /// The site refused it, or it isn't there.
    Refused,
    /// The connection broke.
    Connection,
    /// This device can't play it.
    Unsupported,
    /// It has mistakes in it.
    Damaged,
    /// Something else.
    Other,
}

/// Explains why a video does not play.
pub fn playback(problem: PlayProblem) -> String {
    match problem {
        PlayProblem::Refused => l10n().play_refused(),
        PlayProblem::Connection => l10n().play_connection(),
        PlayProblem::Unsupported => l10n().play_unsupported(),
        PlayProblem::Damaged => l10n().play_damaged(),
        PlayProblem::Other => l10n().play_other(),
    }
}

/// Explains an error of a site, and what helps.
pub fn error(site: &str, error: &CallError) -> String {
    use types::{Block, Error, RequestError};
    let error = match error {
        CallError::Site(error) => error,
        CallError::NoPlugin => return l10n().no_plugin(site),
        CallError::NoServer => return l10n().no_server(site),
        CallError::LoggedOut => return l10n().logged_out(site),
        CallError::LoginExpired => return l10n().login_expired(site),
        CallError::TimedOut => return l10n().timed_out(site),
        error => return l10n().plugin_fails(site, error.to_string()),
    };
    match error {
        Error::Unsupported => l10n().unsupported(site),
        Error::NotFound => l10n().not_found(site),
        Error::Blocked(Block::AgeCheck) => l10n().blocked_age(site),
        Error::Blocked(Block::SafeForWorkOnly) => l10n().blocked_safe_for_work(site),
        Error::Blocked(Block::Region) => l10n().blocked_region(site),
        Error::Blocked(Block::Challenge) => l10n().blocked_challenge(site),
        Error::LoginRequired => l10n().login_required(site),
        Error::PremiumRequired => l10n().premium_required(site),
        Error::SiteChanged(detail) => l10n().site_changed(site, detail),
        Error::ServerTooOld => l10n().server_too_old(site),
        Error::Request(RequestError::Status(429)) => l10n().too_many_requests(site),
        Error::Request(RequestError::Status(status @ 500..)) => l10n().site_problem(site, *status),
        Error::Request(RequestError::Status(status)) => l10n().request_refused(site, *status),
        Error::Request(RequestError::TimedOut) => l10n().timed_out(site),
        // The details are only in the log. Nobody can do anything with "dns error".
        Error::Request(RequestError::Network(detail)) if detail.starts_with(OFFLINE) => {
            l10n().offline(site)
        }
        Error::Request(RequestError::Network(_)) => l10n().not_connected(site),
        Error::Request(RequestError::TooLarge) => l10n().too_large(site),
        Error::Request(RequestError::NotAllowed(what)) => l10n().not_allowed(site, what),
    }
}

/// Says that a site doesn't know about a change to the subscriptions.
pub fn not_told_subscription(site: &str, error: &CallError) -> String {
    l10n().not_told_subscription(site, self::error(site, error))
}

/// Says why a plugin doesn't take a value for a setting.
pub fn setting_error(error: &SettingError) -> String {
    match error {
        SettingError::NoSetting => l10n().setting_gone(),
        SettingError::WrongKind => l10n().setting_wrong_kind(),
        SettingError::Number { min, max } => l10n().setting_number(*min, *max),
        SettingError::Text => l10n().setting_text(),
        SettingError::Address => l10n().setting_address(),
        SettingError::NotHttps => l10n().setting_not_https(),
        SettingError::Login => l10n().setting_login(),
        SettingError::Library(error) => l10n().not_saved(error.to_string()),
    }
}

/// Says what came of copying subscriptions.
pub fn copied(site: &str, copied: &Copied) -> String {
    let nobody = copied.new == 0 && (!copied.missing.is_empty() || copied.stopped.is_some());
    let mut words = vec![if nobody { l10n().copied_nobody() } else { l10n().copied(copied.new) }];
    if copied.new_niches > 0 {
        words.push(l10n().copied_niches(copied.new_niches));
    }
    if !copied.missing.is_empty() {
        words.push(l10n().copied_without(and(&copied.missing), site));
    }
    if let Some(why) = &copied.stopped {
        words.push(l10n().copied_some(error(site, why)));
    }
    words.join(" ")
}

/// Says that a site is left alone for a while.
pub fn site_break(site: &str, until: Timestamp, now: Timestamp) -> String {
    let minutes = until.saturating_sub(now).div_ceil(60).max(1);
    let time = match minutes {
        ..90 => l10n().for_minutes(minutes),
        _ => l10n().for_hours(minutes.div_ceil(60)),
    };
    l10n().site_break(site, time)
}

/// Says which sites are not checked for new videos now.
pub fn breaks(core: &Core) -> Vec<String> {
    let sites = core.sites().into_iter().filter_map(|site| {
        let info = site.info();
        let until = core.library().break_until(&info.id).unwrap_or_else(|error| {
            log::warn!("{error}");
            None
        })?;
        Some(site_break(&info.name, until, core.library().now()))
    });
    sites.collect()
}

/// Says why a plugin from a repo isn't used, and what that means.
pub fn plugin_error(name: &str, error: &PluginError) -> String {
    match error {
        PluginError::OtherKey => l10n().plugin_other_key(name),
        PluginError::Changed => l10n().plugin_changed(name),
        PluginError::Key | PluginError::Signature => {
            l10n().plugin_signature(name, error.to_string())
        }
        PluginError::Mismatch { .. } => l10n().plugin_mismatch(name, error.to_string()),
        PluginError::Load(LoadError::Incompatible(_)) => l10n().plugin_incompatible(name),
        PluginError::Load(error) => l10n().plugin_fails(name, error.to_string()),
    }
}

/// Says why the index of a repo can't be used.
pub fn index_error(error: &IndexError) -> String {
    match error {
        IndexError::Format(_) => l10n().index_too_new(),
        error => l10n().index_mistake(error.to_string()),
    }
}

/// Says why something isn't the address of a repo.
pub fn address_error(error: &AddressError) -> String {
    match error {
        AddressError::Invalid => l10n().address_invalid(),
        AddressError::NotHttps => l10n().address_not_https(),
        AddressError::Extra => l10n().address_extra(),
        AddressError::NotARepository => l10n().address_not_a_repository(),
    }
}

/// Explains what went wrong with a plugin or a repo. `name` is what it is called.
pub fn repo_error(name: &str, error: &RepoError) -> String {
    use types::RequestError;
    match error {
        RepoError::Address(error) => address_error(error),
        RepoError::Known => l10n().repo_known(),
        RepoError::Request(RequestError::Status(404)) => l10n().repo_file_missing(name),
        RepoError::Request(RequestError::NotAllowed(what)) => l10n().repo_not_allowed(name, what),
        RepoError::Request(request) => {
            self::error(name, &types::Error::Request(request.clone()).into())
        }
        RepoError::Index(error) => index_error(error),
        RepoError::NotOffered => l10n().repo_not_offered(name),
        RepoError::Blocked(why) => blocked(name, *why),
        RepoError::Older(version) => l10n().repo_older(name, *version),
        RepoError::Plugin(error) => plugin_error(name, error),
        RepoError::ComesWithApp => l10n().comes_with_app(name),
        RepoError::NotInstalled => l10n().not_installed(name),
        RepoError::NoEarlier => l10n().no_earlier(name),
        RepoError::NotWaiting => l10n().update_gone(name),
        RepoError::File(_) | RepoError::Library(_) => {
            l10n().plugin_not_saved(name, error.to_string())
        }
        RepoError::Unavailable => l10n().plugins_unavailable(),
    }
}

/// Says why a plugin that a repo has can't be installed.
pub fn blocked(name: &str, why: Blocked) -> String {
    match why {
        Blocked::OtherAuthor => l10n().blocked_other_author(name),
        Blocked::NotOurs => l10n().blocked_not_ours(name),
        Blocked::OwnFile => l10n().blocked_own_file(name),
    }
}

/// `1:02:03`, or `2:03` if it is shorter.
pub fn time(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// `987`, `1.2K`, `12K` or `3.4M`.
pub fn count(count: u64) -> String {
    // Rounded down, so that it never becomes 1000K.
    let number = |unit| match (count / unit, count / (unit / 10) % 10) {
        (whole @ ..10, tenth @ 1..) => format!("{whole}.{tenth}"),
        (whole, _) => whole.to_string(),
    };
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => l10n().thousands(number(1_000)),
        1_000_000..1_000_000_000 => l10n().millions(number(1_000_000)),
        _ => l10n().billions(number(1_000_000_000)),
    }
}

/// `3 days ago`. Sites often only know it that roughly.
pub fn ago(time: Timestamp, now: Timestamp) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    match now.saturating_sub(time) {
        ..MINUTE => l10n().just_now(),
        age @ ..HOUR => l10n().minutes_ago(age / MINUTE),
        age @ ..DAY => l10n().hours_ago(age / HOUR),
        age if age < 7 * DAY => l10n().days_ago(age / DAY),
        age if age < 30 * DAY => l10n().weeks_ago(age / (7 * DAY)),
        age if age < 365 * DAY => l10n().months_ago(age / (30 * DAY)),
        age => l10n().years_ago(age / (365 * DAY)),
    }
}

/// `1.2K views`.
fn views(views: u64) -> String {
    l10n().views(views, count(views))
}

/// The small line below a title.
pub fn facts(site: &str, item: &VideoItem) -> String {
    let facts = [
        Some(site.to_owned()),
        item.creator.as_ref().map(|creator| creator.name.clone()),
        item.views.map(views),
        item.rating.map(|rating| format!("{rating}%")),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// `18 min` or `2 h 18 min`.
pub fn length(length: Duration) -> String {
    let minutes = length.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => l10n().minutes(minutes),
        (hours, 0) => l10n().hours(hours),
        (hours, minutes) => l10n().hours_and_minutes(hours, minutes),
    }
}

/// What there is to say about a video, below its title.
pub fn about(site: &str, item: &VideoItem, now: Timestamp) -> String {
    let facts = [
        Some(l10n().on_site(site)),
        item.views.map(views),
        item.rating.map(|rating| l10n().liked_by(rating)),
        item.uploaded.map(|uploaded| l10n().uploaded_ago(ago(uploaded, now))),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The same for a creator, as far as the site says it.
pub fn about_creator(site: &str, videos: Option<u32>, subscribers: Option<u64>) -> String {
    let facts = [
        Some(l10n().on_site(site)),
        videos.map(|videos| l10n().creator_videos(videos)),
        subscribers.map(|number| l10n().creator_subscribers(number, count(number))),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The same for a niche.
pub fn about_niche(site: &str, niche: &Niche) -> String {
    let facts = [
        Some(l10n().on_site(site)),
        niche.members.map(|members| l10n().niche_members(members, count(members))),
        niche.videos.map(|videos| l10n().niche_videos(videos, count(videos))),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The first sentence, which can be a heading, and the others.
pub fn split(words: &str) -> (&str, &str) {
    match words.find(". ").or_else(|| words.find(".\n")) {
        Some(end) => (&words[..=end], words[end + 1..].trim_start()),
        None => (words, ""),
    }
}

/// Says what a check could not find out, and why. `name` is the site's.
pub fn not_checked(name: &str, what: &Look, error: &CallError) -> String {
    let what = match what {
        Look::Creator(creator) => &creator.item.name,
        Look::NewVideos | Look::WatchHistory | Look::AiVideos => name,
    };
    l10n().not_checked(what, self::error(name, error))
}

/// Says what a download does, or what came of it.
pub fn download(download: &Download) -> String {
    let in_quality = |what: String| match download.height {
        Some(height) => l10n().download_in_quality(what, height),
        None => what,
    };
    let size = download.size.map(bytes);
    match &download.state {
        DownloadState::Waiting => l10n().download_state_waiting(),
        DownloadState::Running { interrupted: true, .. } => l10n().download_state_interrupted(),
        DownloadState::Running { received: 0, .. } => l10n().download_state_starting(),
        DownloadState::Running { received, remaining, .. } => {
            let received = bytes(*received);
            let words = in_quality(match size {
                Some(size) => l10n().download_of(received, size),
                None => received,
            });
            match remaining {
                Some(seconds) => {
                    l10n().download_with_time(words, length(Duration::from_secs(*seconds)))
                }
                None => words,
            }
        }
        DownloadState::Finishing => l10n().download_state_finishing(),
        DownloadState::Paused => l10n().download_state_paused(),
        DownloadState::Failed(why) => why.clone(),
        DownloadState::Done => {
            let name = download.file.extension().map(|name| name.to_string_lossy().to_uppercase());
            let words = in_quality(name.unwrap_or_else(|| l10n().download_state_finished()));
            match size {
                Some(size) => l10n().download_with_size(words, size),
                None => words,
            }
        }
    }
}

/// For the button that downloads a video, and whether pressing it does something.
pub fn download_button(download: Option<&Download>) -> (String, bool) {
    let Some(Download { state, file, .. }) = download else { return (l10n().download(), true) };
    match state {
        DownloadState::Waiting => (l10n().download_waits(), false),
        DownloadState::Running { progress: Some(progress), .. } => {
            (l10n().download_progress((progress * 100.0).round()), false)
        }
        DownloadState::Running { .. } => (l10n().download_runs(), false),
        DownloadState::Finishing => (l10n().download_ends(), false),
        DownloadState::Paused => (l10n().download_resume(), true),
        DownloadState::Failed(_) => (l10n().download_again(), true),
        DownloadState::Done if file.exists() => (l10n().downloaded(), false),
        // Someone deleted the file.
        DownloadState::Done => (l10n().download_again(), true),
    }
}

/// `640 MB` or `1.9 GB`.
fn bytes(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    match bytes / MB {
        0 => l10n().kilobytes(bytes / 1000),
        megabytes @ ..1000 => l10n().megabytes(megabytes),
        megabytes => l10n().gigabytes(format!("{}.{}", megabytes / 1000, megabytes / 100 % 10)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(time(Duration::from_secs(5)), "0:05");
        assert_eq!(time(Duration::from_secs(3723)), "1:02:03");
    }

    #[test]
    fn joins_names() {
        let names = ["a", "b", "c"];
        assert_eq!(and(&names[..1]), "a");
        assert_eq!(and(&names[..2]), "a and b");
        assert_eq!(and(&names), "a, b, and c");
        assert_eq!(or(&names), "a, b, or c");
    }

    #[test]
    fn days_have_names() {
        use jiff::civil::date;
        let today = date(2026, 12, 26);
        let words = |year, month, day| day_from(date(year, month, day), today);
        assert_eq!(words(2026, 12, 26), "Today");
        // The clock was wrong.
        assert_eq!(words(2026, 12, 27), "Today");
        assert_eq!(words(2026, 12, 25), "Yesterday");
        assert_eq!(words(2026, 12, 24), "Thursday");
        assert_eq!(words(2026, 12, 19), "December 19");
        assert_eq!(words(2025, 12, 26), "December 26, 2025");
    }

    #[test]
    fn says_what_a_site_cannot_do() {
        assert_eq!(missing("A", &[]), None);
        let words = missing("A", &[Criterion::Sort, Criterion::Height]);
        assert_eq!(words.as_deref(), Some("A can't sort like this or filter by quality."));
    }

    #[test]
    fn says_how_far_someone_watched() {
        let mut item = crate::testing::item("v");
        item.duration = Some(120);
        let mut progress = Progress { position: Duration::from_secs(30), finished: false };
        assert_eq!(watched(&item, &progress), (0.25, "0:30 of 2:00".into()));
        progress.finished = true;
        assert_eq!(watched(&item, &progress), (1.0, "Watched".into()));
    }

    #[test]
    fn ages() {
        assert_eq!(ago(100, 90), "just now");
        assert_eq!(ago(0, 60), "1 minute ago");
        assert_eq!(ago(0, 3 * 86_400 + 5), "3 days ago");
        assert_eq!(ago(0, 800 * 86_400), "2 years ago");
    }

    #[test]
    fn a_missing_connection_has_no_technical_details() {
        let words = |detail: String| {
            let error = types::RequestError::Network(detail);
            let repo = repo_error("A", &RepoError::Request(error.clone()));
            assert_eq!(super::error("A", &types::Error::Request(error).into()), repo);
            repo
        };
        let detail = "client error (Connect): dns error: failed to lookup address information";
        assert_eq!(
            words(detail.into()),
            "Couldn't connect to A. Check your internet connection, or try again later."
        );
        assert_eq!(
            words(format!("{OFFLINE}: {detail}")),
            "Couldn't connect to A, because there was no internet connection. Connect to the \
             internet, then try again."
        );
    }

    #[test]
    fn says_what_was_copied() {
        let mut result = Copied { new: 12, ..Copied::default() };
        assert_eq!(copied("A", &result), "You follow 12 more creators here now.");
        result.missing = vec!["channels".into()];
        assert_eq!(
            copied("A", &result),
            "You follow 12 more creators here now. The channels that you follow are missing: A has \
             changed, and its plugin needs an update."
        );
        let result = Copied { stopped: Some(CallError::TimedOut), ..Copied::default() };
        assert_eq!(
            copied("A", &result),
            "Nobody new could be copied. Some are missing. A took too long to answer."
        );
        assert!(site_break("A", 3600, 0).ends_with("there for 60 minutes."));
        assert!(site_break("A", 7200, 100).ends_with("there for 2 hours."));
    }

    #[test]
    fn says_what_could_not_be_checked() {
        let item =
            types::CreatorItem { id: "c".into(), name: "Ann".into(), avatar: None, ai: false };
        let creator = Look::Creator(crate::SiteCreator { site: "a".into(), item });
        let words = |look| not_checked("A", &look, &CallError::TimedOut);
        assert_eq!(words(creator), "Ann couldn't be checked. A took too long to answer.");
        assert_eq!(words(Look::NewVideos), "A couldn't be checked. A took too long to answer.");
    }

    #[test]
    fn says_what_a_download_does() {
        let mut download = Download {
            id: crate::DownloadId(0),
            video: crate::SiteVideo { site: "a".into(), item: crate::testing::item("v") },
            at: 0,
            file: "folder/video.mp4".into(),
            state: DownloadState::Done,
            height: Some(1080),
            size: Some(1_950_000_000),
        };
        assert_eq!(super::download(&download), "MP4 in 1080p, 1.9 GB");
        download.state = DownloadState::Running {
            received: 640_900_000,
            progress: Some(0.3),
            speed: 0,
            remaining: Some(125),
            interrupted: false,
        };
        assert_eq!(super::download(&download), "640 MB of 1.9 GB in 1080p, 3 min left");
        assert_eq!(bytes(5_300), "5 KB");
    }

    #[test]
    fn counts() {
        let expected =
            [(999, "999"), (1_000, "1K"), (1_290, "1.2K"), (999_999, "999K"), (3_400_000, "3.4M")];
        for (number, words) in expected {
            assert_eq!(count(number), words);
        }
    }
}
