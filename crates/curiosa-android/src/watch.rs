//! A video that someone opened: its page, its comments, and what the player gets.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use curiosa_core::types::{
    Comment, CommentPage, Error, Features, Protocol, Stream, Video, VideoItem,
};
use curiosa_core::words::{self, PlayProblem};
use curiosa_core::{
    Answer, CallError, Comments, Playback, SiteCreator, SiteVideo, Source, l10n, masked_url,
    quality_menu,
};
use url::Url;

use crate::core::{Core, Problem};
use crate::known::{Known, Person, Rows, VideoRow};
use crate::niches::{self, NicheRow, NicheRows};
use crate::playlists::{self, PlaylistChoice};
use crate::run::{Listener, Stop, enter, load, log_problem};

/// After that many refusals one after the other, the rest would be refused too, and asking on makes it worse.
const REFUSALS: u32 = 3;

/// The page of a video.
#[derive(Clone, Debug, uniffi::Record)]
pub struct WatchView {
    /// Empty until the site answered, if someone came from an address.
    pub title: String,
    /// What there is to say about it, below the title.
    pub facts: String,
    /// The address to share.
    pub url: Option<String>,
    /// Who uploaded it.
    pub creator: Option<Person>,
    /// Whether someone follows them.
    pub subscribed: bool,
    /// Whether that can be changed. Nobody new can be followed while incognito.
    pub can_subscribe: bool,
    /// Who else is in it.
    pub people: Vec<Person>,
    /// The niches that it is in.
    pub niches: Vec<NicheRow>,
    /// Words to search for.
    pub tags: Vec<String>,
    /// What the uploader wrote.
    pub description: Option<String>,
    /// Videos like this one.
    pub related: Vec<VideoRow>,
    /// Says how many of those are hidden, because they were made with AI.
    pub hidden_related: Option<String>,
    /// Whether it counts as made with AI.
    pub ai: bool,
    /// Whether everything of its uploader does.
    pub creator_ai: bool,
    /// Whether it can play.
    pub state: State,
    /// What someone can choose for the quality.
    pub qualities: Vec<QualityChoice>,
    /// Whether someone likes it on the site. Only if the site gets to know that.
    pub liked: Option<bool>,
    /// Whether it can be added to playlists and downloads. Not while incognito.
    pub can_keep: bool,
    /// Why the last change didn't work.
    pub told: Option<String>,
}

/// Whether a video can play.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum State {
    /// The site didn't answer yet.
    Loading,
    /// Call [`Watch::start`], if it doesn't play already.
    Ready,
    /// It was made with AI, and the settings hide that. [`Watch::watch_anyway`] plays it.
    Hidden {
        /// What to say.
        words: String,
    },
    /// It doesn't play. [`Watch::reload`] tries everything again.
    Problem {
        /// Why, and what helps.
        words: String,
    },
}

/// A quality in the menu.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct QualityChoice {
    /// For [`Watch::choose`]. `None` is the downloaded file.
    pub stream: Option<u32>,
    /// Such as `Automatic` or `1080p`.
    pub name: String,
    /// Whether the player chooses the height by itself.
    pub automatic: bool,
}

/// What the player needs. Don't log it: the address can have the visitor's IP address, and the login is
/// secret.
#[derive(Clone, uniffi::Record)]
pub struct Play {
    /// Which of the [`QualityChoice`]s it is, or one that looks like it.
    pub stream: Option<u32>,
    /// The address of the video, or of its playlist.
    pub url: String,
    /// Whether that is a playlist (HLS).
    pub playlist: bool,
    /// To send with every request.
    pub headers: HashMap<String, String>,
    /// The value of the header `Authorization`. If there is one, redirects must not be followed.
    pub login: Option<String>,
    /// Where to start, in milliseconds.
    pub position: u64,
    /// Where the video itself starts, behind an intro of the site. It goes there if it starts again.
    pub beginning: u64,
    /// They come from the same hosts.
    pub subtitles: Vec<Subtitle>,
}

/// A file with subtitles.
#[derive(Clone, uniffi::Record)]
pub struct Subtitle {
    /// Where it is.
    pub url: String,
    /// Such as `en`.
    pub language: Option<String>,
    /// What the site calls it.
    pub name: String,
}

/// Why the player stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PlayError {
    /// The site refused it, or it isn't there.
    Refused,
    /// The connection broke.
    Connection,
    /// The phone can't play it.
    Unsupported,
    /// It has mistakes in it.
    Damaged,
    /// Something else.
    Other,
}

/// The comments so far.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CommentsView {
    /// In the order of the site.
    pub threads: Vec<CommentThread>,
    /// What to say below them, such as that there are none.
    pub end: String,
    /// The words for the button that calls [`Watch::more_comments`].
    pub more: Option<String>,
}

/// A comment and the answers to it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CommentThread {
    /// For [`Watch::toggle_replies`].
    pub id: String,
    /// What started it.
    pub comment: CommentRow,
    /// Only if someone opened them.
    pub replies: Vec<CommentRow>,
    /// The words for the button that shows or hides them.
    pub toggle: Option<String>,
}

/// What someone wrote.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CommentRow {
    /// Who.
    pub author: String,
    /// When, and how many like it. Can be empty.
    pub facts: String,
    /// What.
    pub text: String,
}

/// An open video. Closing it remembers where it was, and stops what it still loads.
#[derive(uniffi::Object)]
pub struct Watch(Arc<Inner>);

struct Inner {
    core: curiosa_core::Core,
    known: Arc<Known>,
    /// The folder for downloads.
    downloads: PathBuf,
    listener: Arc<dyn Listener>,
    site: String,
    video: String,
    state: Mutex<WatchState>,
}

struct WatchState {
    /// Known before the details, if the video was in a list.
    item: Option<VideoItem>,
    details: Details,
    /// Whether someone wants to watch it although it is AI.
    anyway: bool,
    playback: Playback,
    /// Why it stopped.
    problem: Option<PlayProblem>,
    /// How many streams were refused, one after the other.
    refusals: u32,
    /// Whether the downloaded file didn't play.
    file_failed: bool,
    /// Whether it is one of someone's favorites on the site, once that is known.
    liked: Option<bool>,
    liking: Option<Stop>,
    told: Option<String>,
    comments: Comments,
    /// The IDs of the comments with visible replies.
    open: HashSet<String>,
    discussion: Discussion,
}

enum Details {
    Loading(#[allow(dead_code, reason = "it is only dropped")] Option<Stop>),
    Ready(Arc<Video>),
    Failed(Arc<CallError>),
}

/// A short that is visible, for the list that loads it.
pub struct ShortWatch(Weak<Inner>);

impl ShortWatch {
    /// Gives it the answer of the site, unless it has one.
    pub fn loaded(&self, result: Result<Arc<Video>, Arc<CallError>>) {
        let Some(watch) = self.0.upgrade() else { return };
        if matches!(watch.state().details, Details::Loading(_)) {
            watch.loaded(result);
            watch.listener.changed();
        }
    }
}

enum Discussion {
    Waiting,
    Loading(#[allow(dead_code, reason = "it is only dropped")] Option<Stop>),
    Failed(CallError),
}

#[uniffi::export]
impl Core {
    /// Opens the page of a video, and asks the site about it.
    pub fn watch(&self, site: String, id: String, listener: Arc<dyn Listener>) -> Arc<Watch> {
        let playback = Playback::new(&self.core, &site, &id);
        let item = self.known.get(&site, &id).map(|video| video.item.clone());
        let watch = Inner::new(self, (site, id), item, playback, listener);
        watch.load();
        Arc::new(Watch(watch))
    }

    /// Opens the ordinary page of a short. It stays out of the history of other videos.
    pub fn watch_short(&self, site: String, id: String, listener: Arc<dyn Listener>) -> Arc<Watch> {
        let Some(video) = self.known.get(&site, &id) else {
            return self.watch(site, id, listener);
        };
        let playback = Playback::short(&self.core, &video);
        let item = Some(video.item.clone());
        let watch = Inner::new(self, (site, id), item, playback, listener);
        watch.load();
        Arc::new(Watch(watch))
    }
}

impl Watch {
    /// A short in a list, which asks the site about it and passes the answer on.
    pub(crate) fn of_short(
        core: &Core,
        video: &SiteVideo,
        playback: Playback,
        listener: Arc<dyn Listener>,
    ) -> Arc<Self> {
        let key = (video.site.clone(), video.item.id.clone());
        Arc::new(Self(Inner::new(core, key, Some(video.item.clone()), playback, listener)))
    }

    pub(crate) fn weak(&self) -> ShortWatch {
        ShortWatch(Arc::downgrade(&self.0))
    }
}

#[uniffi::export]
impl Watch {
    /// The page as it is now.
    pub fn read(&self) -> WatchView {
        self.0.read()
    }

    /// Asks the site again, because the addresses of the streams expire. It continues where it was.
    pub fn reload(&self) {
        let _tokio = enter();
        {
            let mut state = self.0.state();
            state.playback.stop();
            state.problem = None;
            state.refusals = 0;
            state.file_failed = false;
        }
        self.0.load();
        self.0.listener.changed();
    }

    /// Plays it although it was made with AI.
    pub fn watch_anyway(&self) {
        self.0.state().anyway = true;
        self.0.listener.changed();
    }

    /// Marks the video as made with AI, or as not.
    pub fn mark(&self, ai: bool) {
        let mut state = self.0.state();
        // Someone who marks a video doesn't have to stop watching it.
        state.anyway |= state.playback.source().is_some();
        if let Some(video) = self.0.as_item(&state) {
            log_problem(self.0.core.library().mark_ai(&video, ai));
        }
        drop(state);
        self.0.listener.changed();
    }

    /// The same for everything of its uploader.
    pub fn mark_creator(&self, ai: bool) {
        let mut state = self.0.state();
        state.anyway |= state.playback.source().is_some();
        if let Some(creator) = self.0.creator(&state) {
            log_problem(self.0.core.library().mark_ai_creator(&creator, ai));
        }
        drop(state);
        self.0.listener.changed();
    }

    /// Follows its uploader, or stops that. See [`VideoList::subscribe`](crate::VideoList::subscribe).
    pub fn subscribe(&self, follow: bool) -> Result<(), Problem> {
        // Not in the condition, which would keep the lock that `tell` needs.
        let creator = self.0.creator(&self.0.state());
        if let Some(creator) = creator {
            let answer = self.0.core.subscribe(&creator, follow)?;
            self.0.tell(answer);
        }
        self.0.listener.changed();
        Ok(())
    }

    /// Follows one of its niches, or stops that.
    pub fn follow_niche(&self, niche: NicheRow, follow: bool) -> Result<(), Problem> {
        self.0.tell(niches::follow(&self.0.core, niche, follow)?);
        self.0.listener.changed();
        Ok(())
    }

    /// Likes it on the site, or takes that back.
    pub fn like(&self, like: bool) {
        {
            let mut state = self.0.state();
            // As if it was done, because waiting for the site would look broken.
            (state.liked, state.told) = (Some(like), None);
        }
        let watch = Arc::downgrade(&self.0);
        let answer = self.0.core.set_liked(&self.0.site, &self.0.video, like);
        let stop = load(answer, move |result: Result<(), CallError>| {
            let (Some(watch), Err(error)) = (watch.upgrade(), result) else { return };
            {
                let mut state = watch.state();
                state.liked = Some(!like);
                state.told = Some(words::error(&watch.core.site_name(&watch.site), &error));
            }
            watch.listener.changed();
        });
        self.0.state().liking = Some(stop);
        self.0.listener.changed();
    }

    /// All playlists, and which of them have the video.
    pub fn playlists(&self) -> Vec<PlaylistChoice> {
        playlists::choices(&self.0.core, &self.0.site, &self.0.video)
    }

    /// Adds the video to a playlist, or takes it out.
    pub fn put(&self, playlist: i64, put: bool) -> Result<(), Problem> {
        if let Some(video) = self.0.as_item(&self.0.state()) {
            playlists::put(&self.0.core, playlist, &video, put)?;
        }
        Ok(())
    }

    /// Adds the video to the downloads, or carries on with it there.
    pub fn download(&self) -> Result<(), Problem> {
        if let Some(video) = self.0.as_item(&self.0.state()) {
            self.0.core.download(&video, &self.0.downloads)?;
        }
        Ok(())
    }

    /// Adds it to the history, and returns what to play first. Nothing if it is not [`State::Ready`].
    pub fn start(&self) -> Option<Play> {
        let _tokio = enter();
        let mut state = self.0.state();
        if self.0.play_state(&state) != State::Ready {
            return None;
        }
        let video = self.0.as_item(&state)?;
        let has_file = self.0.file(&state).is_some();
        let first = state.playback.first(has_file, state.streams())?;
        state.playback.open(&video);
        self.0.play(&mut state, first)
    }

    /// Plays another quality from the menu, or the file, at the same position.
    pub fn choose(&self, stream: Option<u32>) -> Option<Play> {
        let _tokio = enter();
        let source = stream.map_or(Source::File, |stream| Source::Stream(stream as usize));
        self.0.play(&mut self.0.state(), source)
    }

    /// Call this when there is a picture.
    pub fn works(&self) {
        let mut state = self.0.state();
        state.playback.works();
        state.refusals = 0;
    }

    /// Call this when the player fails. Returns what to try instead. If there is nothing,
    /// [`read`](Self::read) says why.
    pub fn failed(&self, error: PlayError) -> Option<Play> {
        let _tokio = enter();
        let mut state = self.0.state();
        let stream = state.playback.source();
        log::warn!("{}: {stream:?} failed: {error:?}", self.0.site);
        state.refusals = if error == PlayError::Refused { state.refusals + 1 } else { 0 };
        state.file_failed |= stream == Some(Source::File);
        let streams = state.streams().to_vec();
        if state.file_failed && matches!(state.details, Details::Loading(_)) {
            // The site can still have it.
            state.playback.stop();
            drop(state);
            self.0.listener.changed();
            return None;
        }
        if state.refusals >= REFUSALS {
            state.playback.stop();
        } else if let Some(next) = state.playback.failed(&streams) {
            return self.0.play(&mut state, next);
        }
        state.problem = Some(match error {
            PlayError::Refused => PlayProblem::Refused,
            PlayError::Connection => PlayProblem::Connection,
            PlayError::Unsupported => PlayProblem::Unsupported,
            PlayError::Damaged => PlayProblem::Damaged,
            PlayError::Other => PlayProblem::Other,
        });
        drop(state);
        self.0.listener.changed();
        None
    }

    /// Call this a few times in a second, with the position and length in milliseconds. `stopped` means
    /// paused, or at the end. Returns whether the video counts as watched only since now.
    pub fn at(&self, position: u64, length: Option<u64>, stopped: bool) -> bool {
        let _tokio = enter();
        let mut state = self.0.state();
        let before = state.playback.is_watched();
        let length = length.map(Duration::from_millis);
        state.playback.at(Duration::from_millis(position), length, stopped);
        !before && state.playback.is_watched()
    }

    /// Call this when a short starts again. Returns whether it counts as watched only since now.
    pub fn ended(&self) -> bool {
        self.0.state().playback.ended()
    }

    /// Goes to another position, but not behind the end. Returns where the player should go.
    pub fn seek(&self, position: u64) -> u64 {
        let position = self.0.state().playback.seek(Duration::from_millis(position));
        position.as_millis() as u64
    }

    /// Where the video went on from the last time, for some seconds after that. In words.
    pub fn carried(&self) -> Option<String> {
        let carried = self.0.state().playback.carried()?;
        Some(l10n().continued_from(words::time(carried)))
    }

    /// Remembers where the video is. Call this when the player closes.
    pub fn stop(&self) {
        let _tokio = enter();
        self.0.state().playback.stop();
    }

    /// Loads the next comments, or the first ones.
    pub fn more_comments(&self) {
        self.0.load_comments();
        self.0.listener.changed();
    }

    /// Shows or hides the answers to a comment.
    pub fn toggle_replies(&self, id: String) {
        let mut state = self.0.state();
        if !state.open.remove(&id) {
            state.open.insert(id);
        }
        drop(state);
        self.0.listener.changed();
    }

    /// The comments as they are now.
    pub fn comments(&self) -> CommentsView {
        self.0.comments()
    }
}

impl WatchState {
    fn streams(&self) -> &[Stream] {
        match &self.details {
            Details::Ready(details) => details.media.as_ref().map_or(&[], |media| &media.streams),
            _ => &[],
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // It tells the site, if someone wants that.
        let _tokio = enter();
        self.state().playback.stop();
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

impl Inner {
    /// Tells the site whom someone follows. It goes on if they close the page.
    fn tell(self: &Arc<Self>, answer: Answer<'static, ()>) {
        self.state().told = None;
        let watch = Arc::downgrade(self);
        crate::run::finish(answer, move |result: Result<(), CallError>| {
            let (Some(watch), Err(error)) = (watch.upgrade(), result) else { return };
            let site = watch.core.site_name(&watch.site);
            watch.state().told = Some(words::not_told_subscription(&site, &error));
            watch.listener.changed();
        });
    }

    fn new(
        core: &Core,
        (site, video): (String, String),
        item: Option<VideoItem>,
        playback: Playback,
        listener: Arc<dyn Listener>,
    ) -> Arc<Self> {
        let state = WatchState {
            item,
            details: Details::Loading(None),
            anyway: false,
            playback,
            problem: None,
            refusals: 0,
            file_failed: false,
            liked: None,
            liking: None,
            told: None,
            comments: Comments::default(),
            open: HashSet::new(),
            discussion: Discussion::Waiting,
        };
        Arc::new(Self {
            core: core.core.clone(),
            known: core.known.clone(),
            downloads: core.downloads.clone(),
            listener,
            site,
            video,
            state: Mutex::new(state),
        })
    }

    fn state(&self) -> MutexGuard<'_, WatchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// With the ID that this page has, because the site's answer can have another one.
    fn as_item(&self, state: &WatchState) -> Option<SiteVideo> {
        let item = VideoItem { id: self.video.clone(), ..state.item.clone()? };
        Some(SiteVideo { site: self.site.clone(), item })
    }

    /// The finished download, unless it doesn't play.
    fn file(&self, state: &WatchState) -> Option<PathBuf> {
        if state.file_failed {
            return None;
        }
        log_problem(self.core.library().downloaded(&self.as_item(state)?)).flatten()
    }

    fn creator(&self, state: &WatchState) -> Option<SiteCreator> {
        let item = state.item.as_ref()?.creator.clone()?;
        Some(SiteCreator { site: self.site.clone(), item })
    }

    fn load(self: &Arc<Self>) {
        let (core, site, video) = (self.core.clone(), self.site.clone(), self.video.clone());
        let call = async move { core.video(&site, video).await };
        let watch = Arc::downgrade(self);
        // Not while this is locked, because the answer can come at once.
        self.state().details = Details::Loading(None);
        let stop = load(call, move |result| {
            if let Some(watch) = watch.upgrade() {
                watch.loaded(result.map(Arc::new).map_err(Arc::new));
                watch.listener.changed();
            }
        });
        if let Details::Loading(waiting) = &mut self.state().details {
            *waiting = Some(stop);
        }
    }

    fn loaded(&self, result: Result<Arc<Video>, Arc<CallError>>) {
        let mut state = self.state();
        match result {
            Ok(details) => {
                match &details.media {
                    Ok(media) => {
                        state.playback.loaded(media);
                        for (index, stream) in media.streams.iter().enumerate() {
                            let Stream { protocol, quality, codec, .. } = stream;
                            log::info!(
                                "{}: stream {index}: {protocol:?}, {quality:?}, {codec:?}",
                                self.site
                            );
                        }
                    }
                    Err(error) => log::info!("{}: no streams: {error:?}", self.site),
                }
                state.item = Some(details.item.clone());
                state.liked = self.core.is_liked(&self.site, &details);
                state.details = Details::Ready(details);
            }
            Err(error) => {
                log::info!("{}", words::error(&self.site, &error));
                state.details = Details::Failed(error);
            }
        }
    }

    fn play_state(&self, state: &WatchState) -> State {
        let name = self.core.site_name(&self.site);
        let problem = |error: &CallError| State::Problem { words: words::error(&name, error) };
        // It doesn't need the site, and someone who downloaded it wants to see it.
        if state.problem.is_none() && self.file(state).is_some() {
            return State::Ready;
        }
        let details = match &state.details {
            Details::Loading(_) => return State::Loading,
            Details::Failed(error) => return problem(error),
            Details::Ready(details) => details,
        };
        let is_hidden = |video| !state.anyway && self.core.library().hides(&video);
        if self.as_item(state).is_some_and(is_hidden) {
            return State::Hidden { words: l10n().hidden_ai_video() };
        }
        match (&details.media, state.problem) {
            (Err(error), _) => problem(&CallError::Site(error.clone())),
            (Ok(_), Some(why)) => State::Problem { words: words::playback(why) },
            (Ok(_), None) => State::Ready,
        }
    }

    fn read(&self) -> WatchView {
        let maker = Rows::new(&self.core);
        let state = self.state();
        let library = self.core.library();
        let video = self.as_item(&state);
        let creator = video.as_ref().and_then(|video| video.item.creator.as_ref());
        let name = self.core.site_name(&self.site);
        let details = match &state.details {
            Details::Ready(details) => Some(details),
            _ => None,
        };
        let related = details.into_iter().flat_map(|details| &details.related);
        let related =
            related.map(|item| Arc::new(SiteVideo { site: self.site.clone(), item: item.clone() }));
        let (hidden, related): (Vec<_>, Vec<_>) = related.partition(|video| library.hides(video));
        let related = related.iter().map(|video| {
            self.known.add(video);
            maker.row(video)
        });
        // The uploader is often one of the performers.
        let people = details.into_iter().flat_map(|details| &details.performers);
        let people = people.filter(|who| creator.is_none_or(|creator| creator.id != who.id));
        let niche_rows = NicheRows::new(&self.core);
        let niches = details.into_iter().flat_map(|details| &details.niches);
        let subscribed = creator
            .is_some_and(|who| crate::subscriptions::is_followed(&self.core, &self.site, &who.id));
        let file = self.file(&state).map(|_| QualityChoice {
            stream: None,
            name: l10n().downloaded(),
            automatic: false,
        });
        let qualities = quality_menu(state.streams()).into_iter().map(|choice| QualityChoice {
            stream: Some(choice.stream as u32),
            name: choice.name,
            automatic: choice.automatic,
        });
        WatchView {
            title: video.as_ref().map(|video| video.item.title.clone()).unwrap_or_default(),
            facts: video
                .as_ref()
                .map(|video| words::about(&name, &video.item, now()))
                .unwrap_or_default(),
            url: details.map(|details| details.url.clone()),
            creator: creator.map(|creator| Person::new(&self.site, creator)),
            subscribed,
            can_subscribe: creator.is_some() && (subscribed || !library.incognito()),
            people: people.map(|who| Person::new(&self.site, who)).collect(),
            niches: niches.map(|item| niche_rows.row(&self.site, item)).collect(),
            tags: details.map(|details| details.tags.clone()).unwrap_or_default(),
            description: details.and_then(|details| details.description.clone()),
            related: related.collect(),
            hidden_related: words::hidden_ai(hidden.len()),
            ai: video.as_ref().is_some_and(|video| library.is_ai(video)),
            creator_ai: creator.is_some_and(|who| library.is_ai_creator(&self.site, who)),
            state: self.play_state(&state),
            qualities: file.into_iter().chain(qualities).collect(),
            liked: state.liked.filter(|_| self.core.sends_likes(&self.site)),
            can_keep: video.is_some() && !library.incognito(),
            told: state.told.clone(),
        }
    }

    fn play(&self, state: &mut WatchState, source: Source) -> Option<Play> {
        let index = match source {
            Source::Stream(index) => index,
            Source::File => {
                let url = Url::from_file_path(self.file(state)?).ok()?.into();
                state.problem = None;
                log::info!("{}: plays the downloaded file", self.site);
                return Some(Play {
                    stream: None,
                    url,
                    playlist: false,
                    headers: HashMap::new(),
                    login: None,
                    position: state.playback.play(source).as_millis() as u64,
                    beginning: state.playback.beginning().as_millis() as u64,
                    subtitles: vec![],
                });
            }
        };
        let Details::Ready(details) = &state.details else { return None };
        let details = details.clone();
        let media = details.media.as_ref().ok()?;
        let stream = media.streams.get(index)?;
        state.problem = None;
        let position = state.playback.play(source);
        log::info!(
            "{}: plays stream {} of {}: {:?}, {:?}, from {}",
            self.site,
            index + 1,
            media.streams.len(),
            stream.protocol,
            stream.quality,
            masked_url(&stream.url),
        );
        let mut headers =
            HashMap::from([("User-Agent".to_owned(), self.core.user_agent(&self.site).to_owned())]);
        for header in &stream.headers {
            headers.retain(|name, _| !name.eq_ignore_ascii_case(&header.name));
            headers.insert(header.name.clone(), header.value.clone());
        }
        let subtitles = media.subtitles.iter().map(|subtitle| Subtitle {
            url: subtitle.url.clone(),
            language: subtitle.language.clone(),
            name: subtitle
                .name
                .clone()
                .or_else(|| subtitle.language.clone())
                .unwrap_or_else(|| l10n().subtitles()),
        });
        Some(Play {
            stream: Some(index as u32),
            url: stream.url.clone(),
            playlist: stream.protocol == Protocol::Hls,
            headers,
            login: self.core.media_authorization(&self.site, &stream.url),
            position: position.as_millis() as u64,
            beginning: state.playback.beginning().as_millis() as u64,
            subtitles: subtitles.collect(),
        })
    }

    fn load_comments(self: &Arc<Self>) {
        let offered = self
            .core
            .site(&self.site)
            .is_some_and(|site| site.info().features.contains(Features::COMMENTS));
        let cursor = {
            let mut state = self.state();
            if !offered {
                state.discussion = Discussion::Failed(Error::Unsupported.into());
                return;
            }
            if matches!(state.discussion, Discussion::Loading(_)) {
                return;
            }
            let Some(cursor) = state.comments.next() else { return };
            state.discussion = Discussion::Loading(None);
            cursor
        };
        let (core, site, video) = (self.core.clone(), self.site.clone(), self.video.clone());
        let call = async move { core.comments(&site, video, cursor).await };
        let watch = Arc::downgrade(self);
        let stop = load(call, move |result: Result<CommentPage, CallError>| {
            let Some(watch) = watch.upgrade() else { return };
            {
                let mut state = watch.state();
                state.discussion = match result {
                    Ok(page) => {
                        state.comments.add(page);
                        Discussion::Waiting
                    }
                    Err(error) => Discussion::Failed(error),
                };
            }
            watch.listener.changed();
        });
        if let Discussion::Loading(waiting) = &mut self.state().discussion {
            *waiting = Some(stop);
        }
    }

    fn comments(&self) -> CommentsView {
        let state = self.state();
        let (name, now) = (self.core.site_name(&self.site), now());
        let row = |comment: &Comment| CommentRow {
            author: comment.author.clone(),
            facts: words::comment(comment, now),
            text: comment.text.clone(),
        };
        let threads = state.comments.threads().iter().map(|thread| {
            let id = &thread.comment.id;
            let open = state.open.contains(id);
            let count = thread.replies.len();
            CommentThread {
                id: id.clone(),
                comment: row(&thread.comment),
                replies: thread.replies.iter().filter(|_| open).map(row).collect(),
                toggle: (count > 0).then(|| words::replies(open, count)),
            }
        });
        let (end, more) = match (&state.discussion, state.comments.next()) {
            (Discussion::Loading(_), _) => (l10n().loading_comments(), None),
            (Discussion::Failed(CallError::Site(Error::Unsupported | Error::NotFound)), _) => {
                (l10n().no_comments(&name), None)
            }
            (Discussion::Failed(error), _) => {
                (words::error(&name, error), Some(l10n().try_again()))
            }
            (Discussion::Waiting, Some(None)) => (String::new(), Some(l10n().show_comments())),
            (Discussion::Waiting, Some(Some(_))) => (String::new(), Some(l10n().more_comments())),
            (Discussion::Waiting, None) if state.comments.threads().is_empty() => {
                (l10n().no_comments_yet(), None)
            }
            (Discussion::Waiting, None) => (String::new(), None),
        };
        CommentsView { threads: threads.collect(), end, more }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::ListKind;
    use crate::made_up::{self, Changes};

    fn open(core: &Core, id: &str, changes: &Changes) -> (Arc<Watch>, WatchView) {
        let watch = core.watch("alpha".into(), id.into(), changes.listener());
        let view = changes.wait(|| Some(watch.read()).filter(|view| view.state != State::Loading));
        (watch, view)
    }

    #[test]
    fn a_video_tries_its_streams_and_carries_on() {
        let core = made_up::core();
        let changes = Changes::default();
        let (watch, view) = open(&core, "a-3", &changes);
        assert_eq!(view.state, State::Ready);
        assert_eq!(view.creator.unwrap().name, "Rose Madder");
        assert_eq!(view.people.len(), 1);
        assert_eq!(view.related.len(), 8);
        let qualities: Vec<_> = view.qualities.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(qualities, ["Automatic", "1080p", "480p"]);

        let first = watch.start().unwrap();
        assert_eq!((first.stream, first.position), (Some(0), 0));
        assert_eq!(first.headers["Referer"], "https://alpha.test/");
        assert_eq!(
            first.headers["User-Agent"],
            curiosa_core::USER_AGENT,
            "or some servers refuse it"
        );
        let next = watch.failed(PlayError::Refused).unwrap();
        assert_eq!(next.stream, Some(1));
        watch.works();
        assert!(!watch.at(20_000, Some(60_000), false));
        assert_eq!(watch.choose(Some(2)).unwrap().position, 20_000);
        watch.works();
        assert!(watch.at(58_000, Some(60_000), true), "now it counts as watched");
        assert_eq!(watch.seek(90_000), 60_000);
        assert_eq!(watch.seek(30_000), 30_000);
        assert!(watch.failed(PlayError::Damaged).is_none());
        let words = words::playback(PlayProblem::Damaged);
        assert_eq!(watch.read().state, State::Problem { words });
        drop(watch);

        assert_eq!(core.history().read().rows[0].video.id, "a-3");
        let (watch, _) = open(&core, "a-3", &changes);
        assert_eq!(watch.start().unwrap().position, 30_000);
        watch.works();
        watch.at(30_500, Some(60_000), false);
        assert_eq!(watch.carried().as_deref(), Some("Continued from 0:30"));
    }

    #[test]
    fn a_video_can_need_an_account() {
        let core = made_up::core();
        let (watch, view) = open(&core, "a-1", &Changes::default());
        let State::Problem { words } = view.state else { panic!("{:?}", view.state) };
        assert_eq!(words, "Alpha only shows this with a paid account.");
        assert!(watch.start().is_none());
        assert!(core.history().read().rows.is_empty());
    }

    #[test]
    fn stops_asking_a_site_that_refuses() {
        let core = made_up::core();
        let (watch, _) = open(&core, "a-2", &Changes::default());
        watch.start().unwrap();
        assert_eq!(watch.failed(PlayError::Refused).unwrap().stream, Some(1));
        assert_eq!(watch.failed(PlayError::Refused).unwrap().stream, Some(2));
        assert!(watch.failed(PlayError::Refused).is_none(), "although there is a fourth one");
        let words = words::playback(PlayProblem::Refused);
        assert_eq!(watch.read().state, State::Problem { words });
    }

    #[test]
    fn a_video_made_with_ai_asks_first() {
        let core = made_up::core();
        let (watch, view) = open(&core, "robots-2", &Changes::default());
        assert!(matches!(view.state, State::Hidden { .. }));
        assert!(watch.start().is_none());
        watch.watch_anyway();
        assert_eq!(watch.read().state, State::Ready);

        let (watch, view) = open(&core, "a-3", &Changes::default());
        assert!(!view.ai);
        watch.start().unwrap();
        watch.mark(true);
        let view = watch.read();
        assert!(view.ai && view.state == State::Ready, "it goes on");
    }

    #[test]
    fn a_like_that_the_site_does_not_take_goes_back() {
        let core = made_up::core();
        let changes = Changes::default();
        let (watch, view) = open(&core, "a-3", &changes);
        assert_eq!(view.liked, None, "the site isn't told");
        watch.like(true);
        let told = changes.wait(|| watch.read().told);
        assert!(told.starts_with("Alpha"), "{told}");
        assert_eq!(watch.0.state().liked, Some(false));
    }

    #[test]
    fn follows_the_uploader() {
        let core = made_up::core();
        let changes = Changes::default();
        let (watch, view) = open(&core, "a-3", &changes);
        assert!(!view.subscribed);
        // It once waited forever for its own lock.
        let (done, wait) = std::sync::mpsc::channel();
        let same = watch.clone();
        std::thread::spawn(move || {
            same.subscribe(true).unwrap();
            done.send(()).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(watch.read().subscribed);
    }

    #[test]
    fn comments_come_in_pages() {
        let core = made_up::core();
        let changes = Changes::default();
        let (watch, _) = open(&core, "a-3", &changes);
        assert_eq!(watch.comments().more.as_deref(), Some("Show comments"));
        watch.more_comments();
        let loaded = || Some(watch.comments()).filter(|view| !view.end.starts_with("Loading"));
        let first = changes.wait(loaded);
        assert_eq!(first.threads.len(), 4);
        assert_eq!(first.threads[0].toggle.as_deref(), Some("Show 1 reply"));
        assert!(first.threads[0].replies.is_empty());
        watch.toggle_replies(first.threads[0].id.clone());
        assert_eq!(watch.comments().threads[0].replies.len(), 1);
        watch.more_comments();
        let second = changes.wait(loaded);
        assert_eq!((second.threads.len(), second.more), (8, None));
    }

    #[test]
    fn the_title_is_there_at_once_if_the_video_was_in_a_list() {
        let core = made_up::core();
        let changes = Changes::default();
        let list = core.list(ListKind::Popular, changes.listener());
        let row = changes.wait(|| list.read().rows.into_iter().next());
        let watch = core.watch(row.site.clone(), row.id.clone(), changes.listener());
        assert_eq!(watch.read().title, row.title);
    }
}
