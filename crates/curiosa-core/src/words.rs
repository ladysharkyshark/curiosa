//! Turns data into words for people, so that all apps say the same. In English.

use std::time::Duration;

use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::types::{self, Comment, Timestamp, VideoItem};
use crate::{
    AddressError, Blocked, CallError, Copied, Core, Criterion, Download, DownloadState, Feed,
    FeedState, IndexError, LoadError, Look, PluginError, Progress, RepoError, SettingError, What,
};

/// Says that a site has no recommendations without a login.
pub fn recommends_with_login(site: &str) -> String {
    format!("{site} only recommends videos to someone who is logged in.")
}

/// The same if all sites are like that.
pub const NO_RECOMMENDATIONS: &str = "No recommendations yet. Sites recommend videos to people who \
     are logged in. Once you log in to one, its recommendations appear here.";

/// Says that a list hides videos that were made with AI, or nothing if it hides none.
pub fn hidden_ai(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 AI video is hidden.".into()),
        count => Some(format!("{count} AI videos are hidden.")),
    }
}

/// Instead of the videos of a creator who is hidden.
pub const HIDDEN_AI_CREATOR: &str = "Their videos are hidden. This uploader is marked as AI.";

/// Instead of a video that someone opened, for example with its address.
pub const HIDDEN_AI_VIDEO: &str = "This video was made with AI. Your settings hide such videos.";

/// What is at the end of a list, such as what it still loads or why it is empty. Can be nothing.
pub fn feed_end(core: &Core, feed: &Feed) -> String {
    let any = |test: fn(&FeedState) -> bool| feed.sites().any(|(_, state)| test(state));
    if feed.hides_creator() {
        String::new()
    } else if core.sites().is_empty() {
        "There are no plugins, so there are no sites to show.".into()
    } else if feed.sites().next().is_none() {
        let off = core.library().settings().sites_off;
        let all_off = core.sites().iter().all(|site| off.contains(&site.info().id));
        match feed.what() {
            What::Favourites => "Log in to a site in the settings to see your favourites.",
            What::Home(_) if !all_off => "None of your sites has this list.",
            _ => "All sites are turned off in the settings.",
        }
        .into()
    } else if any(|state| matches!(state, FeedState::Loading)) {
        let loading = feed.sites().filter(|(_, state)| matches!(state, FeedState::Loading));
        let names: Vec<_> = loading.map(|(site, _)| core.site_name(site)).collect();
        format!("Loading {}…", names.join(" and "))
    } else if feed.waits() {
        "Loading…".into()
    } else if !feed.videos().is_empty() {
        "That's everything.".into()
    } else if feed.hidden() == 0 && any(|state| matches!(state, FeedState::End)) {
        "Nothing found.".into()
    } else {
        String::new()
    }
}

/// Says which parts of a search a site can't do, if there are any. They are from
/// [`Search::missing`](crate::Search::missing).
pub fn missing(site: &str, criteria: &[Criterion]) -> Option<String> {
    let what = criteria.iter().map(|criterion| match criterion {
        Criterion::Sort => "sort like this",
        Criterion::Duration => "filter by length",
        Criterion::Uploaded => "filter by upload date",
        Criterion::Height => "filter by quality",
    });
    let what = what.collect::<Vec<_>>().join(" or ");
    (!criteria.is_empty()).then(|| format!("{site} can't {what}."))
}

/// Instead of the comments, if there are none.
pub const NO_COMMENTS: &str = "Nobody wrote anything yet.";

/// The same if the site doesn't have any there.
pub fn no_comments(site: &str) -> String {
    format!("{site} has no comments on this.")
}

/// When someone wrote a comment, and how many like it. Can be nothing.
pub fn comment(comment: &Comment, now: Timestamp) -> String {
    let posted = comment.posted.map(|posted| ago(posted, now));
    let likes = comment.likes.filter(|likes| *likes != 0).map(|likes| match likes {
        1 => "1 like".into(),
        likes => format!("{likes} likes"),
    });
    posted.into_iter().chain(likes).collect::<Vec<_>>().join(", ")
}

/// For the button that shows the replies to a comment, or hides them if they are `open`.
pub fn replies(open: bool, count: usize) -> String {
    match (open, count) {
        (false, 1) => "Show 1 reply".into(),
        (false, count) => format!("Show {count} replies"),
        (true, 1) => "Hide the reply".into(),
        (true, _) => "Hide the replies".into(),
    }
}

/// How far someone watched a video, from 0 to 1 and in words.
pub fn watched(item: &VideoItem, progress: &Progress) -> (f32, String) {
    let length = item.duration.map(|seconds| Duration::from_secs(u64::from(seconds)));
    let position = progress.position;
    match length {
        _ if progress.finished => (1.0, "Watched".into()),
        Some(length) => (
            (position.as_secs_f32() / length.as_secs_f32().max(1.0)).min(1.0),
            format!("{} of {}", time(position), time(length)),
        ),
        None => (0.0, time(position)),
    }
}

/// The day of a time where someone is, such as `Yesterday` or `19 December`.
pub fn day(at: Timestamp) -> String {
    let at = i64::try_from(at).ok().and_then(|at| jiff::Timestamp::from_second(at).ok());
    let at = at.unwrap_or_default().to_zoned_datetime(TimeZone::system()).date();
    day_from(at, ZonedDateTime::now().date())
}

fn day_from(day: Date, today: Date) -> String {
    let age = day.until(today).map_or(0, |span| span.get_days());
    match age {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.strftime("%A").to_string(),
        _ if day.year() == today.year() => day.strftime("%-d %B").to_string(),
        _ => day.strftime("%-d %B %Y").to_string(),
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
pub fn playback(problem: PlayProblem) -> &'static str {
    match problem {
        PlayProblem::Refused => {
            "The site didn't send the video. Its address may have expired, so try again."
        }
        PlayProblem::Connection => "The connection to the video broke.",
        PlayProblem::Unsupported => "There is no decoder for this video. Try another quality.",
        PlayProblem::Damaged => "The video is damaged. Try another quality.",
        PlayProblem::Other => "The video stopped because of a problem.",
    }
}

/// Explains an error of a site, and what helps.
pub fn error(site: &str, error: &CallError) -> String {
    use types::{Block, Error, RequestError};
    let error = match error {
        CallError::Site(error) => error,
        CallError::NoPlugin => {
            return format!("There is no plugin for {site}, or it is turned off.");
        }
        CallError::NoServer => {
            return format!("Enter the address of your {site} server in the settings first.");
        }
        CallError::LoggedOut => return format!("Log in to {site} in the settings to see this."),
        CallError::LoginExpired => {
            return format!(
                "Your login for {site} doesn't work any more. Log in again in the settings."
            );
        }
        CallError::TimedOut => return format!("{site} took too long to answer."),
        error => return format!("The plugin for {site} doesn't work: {error}."),
    };
    match error {
        Error::Unsupported => format!("{site} doesn't offer this."),
        Error::NotFound => format!("{site} doesn't have this. It may be deleted or private."),
        Error::Blocked(Block::AgeCheck) => format!(
            "{site} wants to verify your age, which Curiosa can't do. Whether it asks depends on \
             where you connect from."
        ),
        Error::Blocked(Block::SafeForWorkOnly) => format!(
            "{site} only shows its safe-for-work videos here. That depends on where you connect \
             from."
        ),
        Error::Blocked(Block::Region) => format!("{site} doesn't show this in your country."),
        Error::Blocked(Block::Challenge) => {
            format!("{site} wants to check that you're not a robot. Trying again later may help.")
        }
        Error::LoginRequired => format!("{site} only shows this with an account."),
        Error::PremiumRequired => format!("{site} only shows this with a paid account."),
        Error::SiteChanged(detail) => {
            format!("{site} has changed, and its plugin needs an update ({detail}).")
        }
        Error::ServerTooOld => format!(
            "Your {site} server is too old for this plugin. Update the server, then try again."
        ),
        Error::Request(RequestError::Status(429)) => {
            format!("{site} got too many requests from you. Wait a bit.")
        }
        Error::Request(RequestError::Status(status @ 500..)) => {
            format!("{site} has a problem right now (error {status}).")
        }
        Error::Request(RequestError::Status(status)) => {
            format!("{site} refused the request (error {status}).")
        }
        Error::Request(RequestError::TimedOut) => format!("{site} took too long to answer."),
        Error::Request(RequestError::Network(detail)) => {
            format!("Couldn't connect to {site} ({detail}).")
        }
        Error::Request(RequestError::TooLarge) => format!("{site} sent too much data."),
        Error::Request(RequestError::NotAllowed(what)) => {
            format!("The plugin for {site} wanted something that it may not do ({what}).")
        }
    }
}

/// Says why a plugin doesn't take a value for a setting.
pub fn setting_error(error: &SettingError) -> String {
    match error {
        SettingError::NoSetting => "The plugin doesn't have this setting any more.".into(),
        SettingError::WrongKind => "The plugin doesn't take this.".into(),
        SettingError::Number { min, max } => format!("Enter a whole number from {min} to {max}."),
        SettingError::Text => "This is too long, or has characters that don't belong here.".into(),
        SettingError::Address => {
            "This isn't an address. It looks like https://example.com or https://192.0.2.1:8443."
                .into()
        }
        SettingError::NotHttps => {
            "The server needs HTTPS. Otherwise, others in the network could read your login.".into()
        }
        SettingError::Login => {
            "The address can't have a user name or password in it. Log in below instead.".into()
        }
        SettingError::Library(error) => format!("This couldn't be saved: {error}."),
    }
}

/// Says what came of copying subscriptions.
pub fn copied(site: &str, copied: &Copied) -> String {
    let mut words = match copied.new {
        0 => "You follow everyone here already.".into(),
        1 => "You follow 1 more creator here now.".into(),
        new => format!("You follow {new} more creators here now."),
    };
    if copied.new == 0 && (!copied.missing.is_empty() || copied.stopped.is_some()) {
        words = "Nobody new could be copied.".into();
    }
    if !copied.missing.is_empty() {
        let missing = copied.missing.join(" and ");
        words += &format!(
            " The {missing} that you follow are missing: {site} has changed, and its plugin needs an \
             update."
        );
    }
    if let Some(why) = &copied.stopped {
        words += &format!(" Some are missing. {}", error(site, why));
    }
    words
}

/// Says that a site is left alone for a while.
pub fn site_break(site: &str, until: Timestamp, now: Timestamp) -> String {
    let minutes = until.saturating_sub(now).div_ceil(60).max(1);
    let time = match (minutes, minutes.div_ceil(60)) {
        (1, _) => "a minute".into(),
        (..90, _) => format!("{minutes} minutes"),
        (_, hours) => format!("{hours} hours"),
    };
    format!(
        "{site} refused Curiosa's requests, so Curiosa doesn't look for new videos there for {time}."
    )
}

/// Says why a plugin from a repo isn't used, and what that means.
pub fn plugin_error(name: &str, error: &PluginError) -> String {
    match error {
        PluginError::OtherKey => format!(
            "The plugin for {name} is signed with another key than before. Either its author has a \
             new key, or it isn't from them. Only if you're sure that it is, remove the plugin and \
             install it again."
        ),
        PluginError::Changed => format!(
            "The plugin for {name} isn't the file that its author signed. It may be damaged, or \
             somebody changed it."
        ),
        PluginError::Key | PluginError::Signature => {
            format!(
                "The plugin for {name} isn't signed correctly ({error}). Only its author can fix that."
            )
        }
        PluginError::Mismatch { .. } => format!(
            "The plugin for {name} isn't what its repo says ({error}). Only its author can fix that."
        ),
        PluginError::Load(LoadError::Incompatible(_)) => {
            format!("The plugin for {name} is for another version of Curiosa.")
        }
        PluginError::Load(error) => format!("The plugin for {name} doesn't work: {error}."),
    }
}

/// Says why the index of a repo can't be used.
pub fn index_error(error: &IndexError) -> String {
    match error {
        IndexError::Format(_) => {
            "This repo is for a newer version of Curiosa. Update the app to use it.".into()
        }
        error => format!("This repo has a mistake that only its owner can fix: {error}."),
    }
}

/// Says why something isn't the address of a repo.
pub fn address_error(error: &AddressError) -> &'static str {
    match error {
        AddressError::Invalid => "This isn't an address. It has to start with https://.",
        AddressError::NotHttps => "The address has to start with https://.",
        AddressError::Extra => {
            "The address can't have a login, or anything after a question mark or hash sign."
        }
        AddressError::NotARepository => {
            "Use the address of the repository's main page, such as https://github.com/OWNER/REPO."
        }
    }
}

/// Explains what went wrong with a plugin or a repo. `name` is what it is called.
pub fn repo_error(name: &str, error: &RepoError) -> String {
    use types::RequestError;
    match error {
        RepoError::Address(error) => address_error(error).into(),
        RepoError::Known => "This repo is in the list already.".into(),
        RepoError::Request(RequestError::Status(404)) => {
            format!(
                "A file for {name} is missing. The address may be wrong, or the repo is private."
            )
        }
        RepoError::Request(RequestError::NotAllowed(what)) => {
            format!("{name} wanted something that it may not do ({what}).")
        }
        RepoError::Request(request) => {
            self::error(name, &types::Error::Request(request.clone()).into())
        }
        RepoError::Index(error) => index_error(error),
        RepoError::NotOffered => {
            format!("The repo has no plugin for {name} that fits this version of Curiosa.")
        }
        RepoError::Blocked(why) => blocked(name, *why),
        RepoError::Older(version) => format!(
            "The repo has an older plugin for {name} than version {version}, which you had already."
        ),
        RepoError::Plugin(error) => plugin_error(name, error),
        RepoError::ComesWithApp => {
            format!("The plugin for {name} comes with Curiosa. You can only turn it off.")
        }
        RepoError::NotInstalled => format!("The plugin for {name} isn't installed."),
        RepoError::NoEarlier => format!("There is no earlier plugin for {name}."),
        RepoError::NotWaiting => format!("This update for {name} isn't there any more."),
        RepoError::File(_) | RepoError::Library(_) => {
            format!("The plugin for {name} couldn't be saved: {error}.")
        }
        RepoError::Unavailable => "Plugins can't be installed here.".into(),
    }
}

/// Says why a plugin that a repo has can't be installed.
pub fn blocked(name: &str, why: Blocked) -> String {
    match why {
        Blocked::OtherAuthor => format!(
            "You have a plugin for {name} by someone else. This one could use your login there, so \
             remove the other one first."
        ),
        Blocked::NotOurs => {
            format!("The plugin for {name} should be one of Curiosa's own, but isn't signed by us.")
        }
        Blocked::OwnFile => {
            format!(
                "You have a file of your own for {name}. Delete that first, and restart Curiosa."
            )
        }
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
    let (unit, name) = match count {
        0..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "K"),
        1_000_000..1_000_000_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "B"),
    };
    // Rounded down, so that it never becomes 1000K.
    match (count / unit, count / (unit / 10) % 10) {
        (whole @ ..10, tenth @ 1..) => format!("{whole}.{tenth}{name}"),
        (whole, _) => format!("{whole}{name}"),
    }
}

/// `3 days ago`. Sites often only know it that roughly.
pub fn ago(time: Timestamp, now: Timestamp) -> String {
    const DAY: u64 = 24 * 60 * 60;
    let age = now.saturating_sub(time);
    let units = [
        (365 * DAY, "year"),
        (30 * DAY, "month"),
        (7 * DAY, "week"),
        (DAY, "day"),
        (60 * 60, "hour"),
        (60, "minute"),
    ];
    match units.into_iter().find(|(length, _)| age >= *length) {
        Some((length, unit)) => match age / length {
            1 => format!("1 {unit} ago"),
            number => format!("{number} {unit}s ago"),
        },
        None => "just now".into(),
    }
}

/// The small line below a title.
pub fn facts(site: &str, item: &VideoItem) -> String {
    let facts = [
        Some(site.to_owned()),
        item.creator.as_ref().map(|creator| creator.name.clone()),
        item.views.map(|views| format!("{} views", count(views))),
        item.rating.map(|rating| format!("{rating}%")),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// `18 min` or `2 h 18 min`.
pub fn length(length: Duration) -> String {
    let minutes = length.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// What there is to say about a video, below its title.
pub fn about(site: &str, item: &VideoItem, now: Timestamp) -> String {
    let facts = [
        Some(format!("On {site}")),
        item.views.map(|views| format!("{} views", count(views))),
        item.rating.map(|rating| format!("liked by {rating}%")),
        item.uploaded.map(|uploaded| format!("uploaded {}", ago(uploaded, now))),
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
    format!("{what} couldn't be checked. {}", self::error(name, error))
}

/// Says what a download does, or what came of it.
pub fn download(download: &Download) -> String {
    let quality = download.height.map(|height| format!(" in {height}p")).unwrap_or_default();
    let size = download.size.map(bytes);
    match &download.state {
        DownloadState::Waiting => "Waiting".into(),
        DownloadState::Running { received: 0, .. } => "Starting".into(),
        DownloadState::Running { received, remaining, .. } => {
            let received = bytes(*received);
            let of = size.map(|size| format!(" of {size}")).unwrap_or_default();
            let left = remaining
                .as_ref()
                .map(|seconds| format!(", {} left", length(Duration::from_secs(*seconds))))
                .unwrap_or_default();
            format!("{received}{of}{quality}{left}")
        }
        DownloadState::Finishing => "Joining its parts into one file".into(),
        DownloadState::Paused => "Paused".into(),
        DownloadState::Failed(why) => why.clone(),
        DownloadState::Done => {
            let name = download.file.extension().map(|name| name.to_string_lossy().to_uppercase());
            let size = size.map(|size| format!(", {size}")).unwrap_or_default();
            format!("{}{quality}{size}", name.unwrap_or_else(|| "Finished".into()))
        }
    }
}

/// `640 MB` or `1.9 GB`.
fn bytes(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    match bytes / MB {
        0 => format!("{} KB", bytes / 1000),
        megabytes @ ..1000 => format!("{megabytes} MB"),
        megabytes => format!("{}.{} GB", megabytes / 1000, megabytes / 100 % 10),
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
    fn days_have_names() {
        use jiff::civil::date;
        let today = date(2026, 12, 26);
        let words = |year, month, day| day_from(date(year, month, day), today);
        assert_eq!(words(2026, 12, 26), "Today");
        // The clock was wrong.
        assert_eq!(words(2026, 12, 27), "Today");
        assert_eq!(words(2026, 12, 25), "Yesterday");
        assert_eq!(words(2026, 12, 24), "Thursday");
        assert_eq!(words(2026, 12, 19), "19 December");
        assert_eq!(words(2025, 12, 26), "26 December 2025");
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
            id: crate::DownloadId::any(),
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
