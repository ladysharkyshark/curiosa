//! What an app's player gets, and what the library remembers about it.

use std::time::Duration;

use crate::types::{Stream, Video};
use crate::{Core, LibraryError, SiteVideo, best_stream};

/// How far a video moves before the library remembers it. Pausing and closing do that too.
const SAVE: Duration = Duration::from_secs(5);
/// How long an app says that the video carried on where it was.
const CARRIED: Duration = Duration::from_secs(8);

/// Something that can be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The stream with this index.
    Stream(usize),
    /// The downloaded file.
    File,
}

/// What someone watches: which stream or file plays, and where the video is.
///
/// It knows nothing about the player. The app tells it what the player does, and gives the player what
/// this returns. Dropping it is like [`stop`](Self::stop).
pub struct Playback {
    core: Core,
    site: String,
    video: String,
    source: Option<Source>,
    /// Whether the source had a picture.
    worked: bool,
    position: Duration,
    length: Option<Duration>,
    /// What the library has.
    saved: Duration,
    watched: bool,
    carried: Option<Duration>,
}

impl Playback {
    /// Of the video with this ID.
    pub fn new(core: &Core, site: &str, video: &str) -> Self {
        Self {
            core: core.clone(),
            site: site.into(),
            video: video.into(),
            source: None,
            worked: false,
            position: Duration::ZERO,
            length: None,
            saved: Duration::ZERO,
            watched: false,
            carried: None,
        }
    }

    /// What to play first: the downloaded file if there is one, or else the best stream that the
    /// settings allow. The streams are those of [`Core::video`].
    pub fn first(&self, has_file: bool, streams: &[Stream]) -> Option<Source> {
        if has_file {
            return Some(Source::File);
        }
        let max_height = self.core.library().settings().max_height;
        (!streams.is_empty()).then(|| Source::Stream(best_stream(streams, max_height)))
    }

    /// Adds the video to the history, and finds out where to carry on. Call it before the first
    /// [`play`](Self::play).
    ///
    /// Recommendations learn from the `details`, if the site returned them already.
    pub fn open(&mut self, video: &SiteVideo, details: Option<&Video>) {
        let position = log_problem(self.core.library().open_video(video)).flatten();
        if let Some(details) = details {
            self.core.learn(&self.site, &self.video, details);
        }
        let Some(position) = position else { return };
        // If someone comes back to a page, that already has a position.
        if self.position.is_zero() {
            self.position = position;
            self.carried = Some(position);
        }
    }

    /// Call this when the player gets a source. It should start at the returned position.
    pub fn play(&mut self, source: Source) -> Duration {
        self.stop();
        self.source = Some(source);
        self.position
    }

    /// Call this when the source has a picture.
    pub fn works(&mut self) {
        self.worked = self.source.is_some();
    }

    /// Call this when the player fails. Returns what to try instead, or nothing if the video stops.
    ///
    /// A stream that never had a picture may not be for us, so the next best one gets a try.
    pub fn failed(&mut self, streams: &[Stream]) -> Option<Source> {
        let next = match self.source? {
            Source::File => self.first(false, streams),
            Source::Stream(index) => Some(Source::Stream(index + 1)),
        };
        let exists =
            |source: &Source| matches!(source, Source::Stream(index) if *index < streams.len());
        let next = next.filter(|next| !self.worked && exists(next));
        if next.is_none() {
            self.stop();
        }
        next
    }

    /// Call this a few times in a second. `stopped` means paused, or at the end.
    ///
    /// Returns whether the library remembered the position.
    pub fn at(&mut self, position: Duration, length: Option<Duration>, stopped: bool) -> bool {
        // Before there is a picture, it can still be 0 instead of where it starts.
        if !self.worked {
            return false;
        }
        self.position = position;
        self.length = length;
        self.carried = self.carried.filter(|carried| position < *carried + CARRIED);
        // At once if it stopped, because nothing may follow.
        let change = position.abs_diff(self.saved);
        let save = change >= SAVE || stopped && !change.is_zero();
        if save {
            self.save(stopped);
        }
        save
    }

    /// Goes to another place in the video, but not behind its end. Returns where the player should go.
    pub fn seek(&mut self, position: Duration) -> Duration {
        self.carried = None;
        self.position = position.min(self.length.unwrap_or(Duration::MAX));
        self.position
    }

    /// Remembers where the video is. Call this when the player closes.
    pub fn stop(&mut self) {
        if self.worked {
            self.save(true);
        }
        (self.source, self.worked) = (None, false);
    }

    /// Also tells the site, if someone wants that.
    fn save(&mut self, stopped: bool) {
        let (site, video) = (&self.site, &self.video);
        let result = self.core.watched_to(site, video, self.position, self.length, stopped);
        self.watched = log_problem(result).unwrap_or(self.watched);
        self.saved = self.position;
    }

    /// What plays now.
    pub fn source(&self) -> Option<Source> {
        self.source
    }

    /// Where the video is, or where it starts.
    pub fn position(&self) -> Duration {
        self.position
    }

    /// Whether the video counts as watched.
    pub fn is_watched(&self) -> bool {
        self.watched
    }

    /// Where someone stopped the last time, for some seconds after the video went on from there.
    pub fn carried(&self) -> Option<Duration> {
        self.carried
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The video goes on without the library.
fn log_problem<T>(result: Result<T, LibraryError>) -> Option<T> {
    result.inspect_err(|error| log::warn!("{error}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use crate::testing::item;
    use crate::types::{Protocol, Quality};

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    const LENGTH: Option<Duration> = Some(seconds(600));

    fn core() -> Core {
        Core::with_sites(vec![], Library::in_memory().unwrap())
    }

    fn video() -> SiteVideo {
        SiteVideo { site: "a".into(), item: item("v") }
    }

    fn streams() -> Vec<Stream> {
        let stream = |height| Stream {
            url: String::new(),
            protocol: Protocol::Hls,
            quality: Quality::Height(height),
            codec: None,
            headers: vec![],
        };
        vec![stream(1080), stream(720), stream(480)]
    }

    fn saved(core: &Core) -> Duration {
        core.library().progress("a", "v").unwrap().unwrap().position
    }

    #[test]
    fn tries_the_next_stream_only_before_it_worked() {
        let core = core();
        let mut playback = Playback::new(&core, "a", "v");
        assert_eq!(playback.first(false, &[]), None);
        assert_eq!(playback.first(false, &streams()), Some(Source::Stream(0)));
        playback.play(Source::Stream(1));
        assert_eq!(playback.failed(&streams()), Some(Source::Stream(2)));
        playback.play(Source::Stream(2));
        assert_eq!(playback.failed(&streams()), None);
        assert_eq!(playback.source(), None);

        playback.play(Source::Stream(0));
        playback.works();
        assert_eq!(playback.failed(&streams()), None);
    }

    #[test]
    fn a_file_comes_first_and_then_the_quality_from_the_settings() {
        let core = core();
        core.library().change_settings(|settings| settings.max_height = Some(720)).unwrap();
        let mut playback = Playback::new(&core, "a", "v");
        assert_eq!(playback.first(true, &streams()), Some(Source::File));
        playback.play(Source::File);
        assert_eq!(playback.failed(&streams()), Some(Source::Stream(1)));
        // Without network, there are no streams.
        playback.play(Source::File);
        assert_eq!(playback.failed(&[]), None);
    }

    #[test]
    fn remembers_the_position_now_and_then() {
        let core = core();
        let mut playback = Playback::new(&core, "a", "v");
        playback.open(&video(), None);
        assert_eq!(playback.play(Source::Stream(0)), Duration::ZERO);
        assert!(!playback.at(seconds(50), LENGTH, false), "there was no picture yet");
        playback.works();
        assert!(!playback.at(seconds(4), LENGTH, false));
        assert!(playback.at(seconds(60), LENGTH, false));
        assert!(!playback.at(seconds(62), LENGTH, false));
        assert_eq!(saved(&core), seconds(60));
        assert!(playback.at(seconds(62), LENGTH, true));
        assert!(!playback.at(seconds(62), LENGTH, true));
        assert_eq!(playback.seek(seconds(9000)), seconds(600));
        assert_eq!(playback.seek(seconds(100)), seconds(100));
        // Another quality goes on there, and closing remembers it.
        assert_eq!(playback.play(Source::Stream(1)), seconds(100));
        assert_eq!(saved(&core), seconds(100));
        playback.works();
        playback.at(seconds(103), LENGTH, false);
        assert!(!playback.is_watched());
        drop(playback);
        assert_eq!(saved(&core), seconds(103));
    }

    #[test]
    fn carries_on_and_says_so_for_a_moment() {
        let core = core();
        let mut playback = Playback::new(&core, "a", "v");
        playback.open(&video(), None);
        playback.play(Source::Stream(0));
        playback.works();
        playback.at(seconds(60), LENGTH, false);
        drop(playback);

        let mut playback = Playback::new(&core, "a", "v");
        playback.open(&video(), None);
        assert_eq!(playback.play(Source::Stream(0)), seconds(60));
        playback.works();
        playback.at(seconds(67), LENGTH, false);
        assert_eq!(playback.carried(), Some(seconds(60)));
        playback.at(seconds(68), LENGTH, false);
        assert_eq!(playback.carried(), None);
        playback.at(seconds(560), LENGTH, false);
        assert!(playback.is_watched());
    }
}
