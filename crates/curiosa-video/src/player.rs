use std::collections::VecDeque;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Poll, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_video::prelude::*;
use iced::futures::Stream;
use raw_window_handle::HasWindowHandle;

use crate::color;
use crate::subtitles::{File, Line, SubtitleTrack, Subtitles};
use crate::wayland::{Area, Awake, Display, Rect, Stage};

/// Something that went wrong with a video.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

/// The kinds of [`Error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// GStreamer could not start, or one of the plugins that every video needs is not installed.
    MissingPlugin,
    /// The app does not run on Wayland.
    NotWayland,
    /// The connection to the compositor does not work.
    Display,
    /// There is nothing at the address.
    NotFound,
    /// The address needs a permission that we do not have.
    Forbidden,
    /// Reading the video failed, for example because the network is down.
    Read,
    /// No decoder for this video is installed, or it is not a video.
    Unsupported,
    /// The video is damaged.
    Decode,
    /// Anything else.
    Other,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    /// What kind of error it is.
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub(crate) fn from_gstreamer(error: &gst::glib::Error) -> Self {
        use gst::{CoreError, ResourceError, StreamError};
        let kind = if let Some(error) = error.kind::<ResourceError>() {
            match error {
                ResourceError::NotFound => ErrorKind::NotFound,
                ResourceError::NotAuthorized => ErrorKind::Forbidden,
                ResourceError::OpenRead | ResourceError::Read | ResourceError::Seek => {
                    ErrorKind::Read
                }
                _ => ErrorKind::Other,
            }
        } else if let Some(error) = error.kind::<StreamError>() {
            match error {
                StreamError::TypeNotFound | StreamError::WrongType | StreamError::CodecNotFound => {
                    ErrorKind::Unsupported
                }
                StreamError::Decode | StreamError::Demux | StreamError::Format => ErrorKind::Decode,
                _ => ErrorKind::Other,
            }
        } else if error.matches(CoreError::MissingPlugin) {
            ErrorKind::Unsupported
        } else {
            ErrorKind::Other
        };
        Self::new(kind, error.message())
    }
}

/// What a video is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum State {
    /// There is no picture yet. Loading starts when the video is first shown in a window.
    Loading,
    /// It is playing.
    Playing,
    /// It is paused.
    Paused,
    /// It is waiting for more data, and continues by itself.
    Buffering,
    /// It reached the end. [`Video::play`] starts it again.
    Ended,
    /// It stopped because of an error. [`Video::play`] tries again.
    Failed,
}

/// Something that happened to a video.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// [`Video::state`] changed.
    State(State),
    /// The length of the video is known, or changed.
    Duration(Duration),
    /// This much of the buffer is full, in percent. Below 100, the video waits.
    Buffering(u8),
    /// The last [`Video::seek`] or [`Video::set_speed`] did not work, because this video cannot. It
    /// keeps the speed that it had.
    NotSeekable,
    /// [`Video::subtitle_tracks`] changed.
    SubtitleTracks,
    /// There is a new [`Video::subtitle`].
    Subtitle,
    /// The subtitles from a separate file could not be loaded. The video plays without them.
    SubtitlesFailed(Error),
    /// Playback stopped, and the state is now [`State::Failed`].
    Error(Error),
}

/// Where the decoded frames are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Memory {
    /// In GPU memory that the compositor uses directly.
    DmaBuf,
    /// In ordinary memory. The compositor has to copy each frame to the GPU.
    System,
}

/// A video from a file or the internet.
///
/// It loads once the widget for it is visible, and stops when it is dropped. Dropping it waits until
/// GStreamer has stopped, but not longer than 2 seconds.
///
/// The methods return immediately, and what they lead to is reported by [`Self::events`]. They can be
/// called at any time: before the video has loaded, they apply as soon as it has.
pub struct Video {
    player: Arc<Player>,
    bus: Option<JoinHandle<()>>,
    subtitle_file: Option<File>,
}

/// Prepares a [`Video`] with subtitles from a separate file, or with HTTP headers.
#[derive(Debug, Clone)]
#[must_use]
pub struct VideoBuilder {
    uri: String,
    subtitles: Option<String>,
    headers: Headers,
    rgb_for_bt709: bool,
    bt709_for_untagged_hd: bool,
}

impl VideoBuilder {
    /// Converts compatible BT.709 NV12 DMA-BUF frames to RGB on the GPU before sending them to
    /// Wayland. This helps on compositors that do not use the video's matrix and range. It costs
    /// extra GPU time and is off by default. Playback uses its usual path when the converter or
    /// a compatible RGB DMA-BUF format is unavailable, and when the compositor says that it can show
    /// BT.709 itself. [`color_support`](crate::color_support) tells which of these it is.
    pub fn rgb_for_bt709(mut self, enabled: bool) -> Self {
        self.rgb_for_bt709 = enabled;
        self
    }

    /// Whether video in HD that doesn't say which colors it uses counts as BT.709. Off by default, because it
    /// is a guess: one that uses BT.601 would get wrong colors. mpv guesses the same, for video that is at
    /// least 1280 pixels wide or more than 576 high.
    ///
    /// A compositor that can show BT.709 itself is then told so. For others, this only matters together with
    /// [`rgb_for_bt709`](Self::rgb_for_bt709).
    ///
    /// Video that only names the matrix of BT.709 doesn't need this.
    pub fn bt709_for_untagged_hd(mut self, enabled: bool) -> Self {
        self.bt709_for_untagged_hd = enabled;
        self
    }

    /// Adds subtitles from another URI, such as an SRT or WebVTT file. They are one of the
    /// [`Video::subtitle_tracks`], and start out hidden like the others.
    pub fn subtitles(mut self, uri: &str) -> Self {
        self.subtitles = Some(uri.into());
        self
    }

    /// Sends this header with HTTP requests, for example a `Referer` that the server wants. Another
    /// one with the same name replaces it.
    ///
    /// The subtitles get it too, also from another server. With HLS and DASH, every header is sent
    /// for the first playlist, but only `Referer`, `User-Agent` and `Cookie` for the rest. If the
    /// first one is in a `data:` URI, only `Referer` and `User-Agent` are sent.
    ///
    /// With `Authorization`, redirects fail, because GStreamer could send it to another server.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.0.retain(|(other, _)| !other.eq_ignore_ascii_case(name));
        self.headers.0.push((name.into(), value.into()));
        self
    }

    /// Prepares the video.
    ///
    /// # Errors
    ///
    /// The same as for [`Video::new`]. Problems with the subtitles are reported as an
    /// [`Event::SubtitlesFailed`] later.
    pub fn build(self) -> Result<Video, Error> {
        Video::create(self)
    }
}

/// The names and values of HTTP headers.
#[derive(Clone, Default)]
pub(crate) struct Headers(Vec<(String, String)>);

impl Headers {
    /// Adds them to the requests of a `playbin3` or `uridecodebin3`.
    pub fn send_from(&self, element: &gst::Element) {
        let headers = self.clone();
        element.connect("source-setup", false, move |values| {
            let source: gst::Element = values[1].get().expect("the signal has the source");
            headers.set_on(&source);
            None
        });
    }

    /// Tells the element for HLS which headers to send. An HTTP source does this by itself, but one
    /// for a `data:` URI has no headers.
    fn announce_from(&self, source: &gst::Element) {
        let mut headers = gst::Structure::new_empty("request-headers");
        for (name, value) in &self.0 {
            headers.set(name.as_str(), value);
        }
        // An HTTP source would send this one. Without any, some servers refuse the request.
        if !self.0.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
            let (major, minor, micro, _) = gst::version();
            headers.set("User-Agent", format!("GStreamer souphttpsrc {major}.{minor}.{micro}"));
        }
        let event = gst::Structure::builder("http-headers").field("request-headers", headers);
        let event = gst::event::CustomDownstreamSticky::new(event.build());
        let pad = source.static_pad("src").expect("sources have an output");
        pad.add_probe(gst::PadProbeType::BUFFER, move |pad, _| {
            pad.push_event(event.clone());
            gst::PadProbeReturn::Remove
        });
    }

    fn set_on(&self, source: &gst::Element) {
        if source.factory().is_some_and(|factory| factory.name() == "dataurisrc") {
            self.announce_from(source);
            return;
        }
        // Files have no headers.
        if self.0.is_empty() || source.find_property("extra-headers").is_none() {
            return;
        }
        let mut extra = gst::Structure::new_empty("extra-headers");
        for (name, value) in &self.0 {
            // As an extra header, GStreamer's own name would be sent too.
            if name.eq_ignore_ascii_case("user-agent") {
                source.set_property("user-agent", value);
            } else {
                extra.set(name.as_str(), value);
            }
            if name.eq_ignore_ascii_case("authorization") {
                source.set_property("automatic-redirect", false);
            }
        }
        source.set_property("extra-headers", extra);
    }
}

// The values can be secret.
impl fmt::Debug for Headers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.iter().map(|(name, _)| name)).finish()
    }
}

pub(crate) struct Player {
    id: u64,
    pipeline: gst::Element,
    volume: gst::Element,
    rgb_for_bt709: bool,
    bt709_for_untagged_hd: bool,
    control: Mutex<Control>,
    /// Separate from `control`, because GStreamer's threads change it, and `control` is locked while
    /// waiting for them. If both are needed, `control` is locked first.
    subtitles: Mutex<Subtitles>,
    events: Mutex<Events>,
}

struct Control {
    screen: Option<Screen>,
    /// The window that this video could not be shown in.
    failed_window: Option<u64>,
    /// Whether the app wants it to play.
    playing: bool,
    speed: f64,
    /// The speed that GStreamer plays at. It only changes with a seek.
    applied_speed: f64,
    /// Whether there is a picture, so that seeking works.
    loaded: bool,
    /// Whether the first seek isn't done yet. Nothing is shown until then, because the picture would be
    /// from the start of the video.
    jumping: bool,
    /// Whether the video cannot be paused, because it is live. Then it cannot buffer either.
    live: bool,
    buffering: bool,
    ended: bool,
    failed: bool,
    closed: bool,
    /// The seek that GStreamer is working on.
    seeking: Option<Duration>,
    /// The seek that comes after it. Newer ones replace it, so dragging a slider stays fast.
    next_seek: Option<Duration>,
    duration: Option<Duration>,
    reported: State,
}

/// The place where the video is shown.
struct Screen {
    window: u64,
    stage: Arc<Stage>,
    sink: gst::Element,
    area: Area,
    visible: bool,
    /// Keeps the screen on while the video plays.
    awake: Option<Awake>,
}

#[derive(Default)]
struct Events {
    queue: VecDeque<Event>,
    waker: Option<Waker>,
    closed: bool,
}

/// How long dropping a video waits for GStreamer. It normally takes a fraction of this.
const STOP: Duration = Duration::from_secs(2);

/// If nobody listens to the events, only this many are kept.
const MAX_EVENTS: usize = 64;

/// The name of the message that ends the bus thread.
const CLOSE: &str = "curiosa-close";

impl Video {
    /// Prepares the video at a URI, such as `https://…` or `file:///…`. It starts out paused.
    ///
    /// A `data:` URI can have an HLS playlist, for example to join several qualities into one with
    /// automatic switching. The addresses in it have to be complete.
    ///
    /// The path in a `file` URI needs escapes for some characters, such as `%25` for `%`. GLib's
    /// `filename_to_uri` makes one from a path.
    ///
    /// # Errors
    ///
    /// If GStreamer or a plugin that every video needs is missing. Problems with the address or the
    /// video itself are reported as an [`Event::Error`] later.
    pub fn new(uri: &str) -> Result<Self, Error> {
        Self::builder(uri).build()
    }

    /// The same as [`Self::new`], but with more options.
    pub fn builder(uri: &str) -> VideoBuilder {
        VideoBuilder {
            uri: uri.into(),
            subtitles: None,
            headers: Headers::default(),
            rgb_for_bt709: false,
            bt709_for_untagged_hd: false,
        }
    }

    fn create(builder: VideoBuilder) -> Result<Self, Error> {
        let VideoBuilder { uri, subtitles, headers, rgb_for_bt709, bt709_for_untagged_hd } =
            builder;
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        gst::init().map_err(|error| Error::new(ErrorKind::MissingPlugin, error.to_string()))?;
        let pipeline = gst::ElementFactory::make("playbin3")
            .property("uri", uri)
            .build()
            .map_err(|_| Error::new(ErrorKind::MissingPlugin, "GStreamer has no playbin3"))?;
        headers.send_from(&pipeline);
        pipeline.connect("deep-element-added", false, |values| {
            let element: gst::Element = values[2].get().expect("the signal has the element");
            // Many sites count empty packets in HLS, and without this, a key frame is lost each time.
            // GStreamer will do the same in 1.30. Before that, only our patched version can.
            let counter = "ignore-continuity-counter";
            if element.has_property_with_type(counter, bool::static_type()) {
                element.set_property(counter, true);
            }
            None
        });
        // Leaves out what would copy frames out of GPU memory: deinterlacing and colour balance.
        pipeline.set_property_from_str("flags", "video+audio+text+buffering");
        // Drawing subtitles would do that too, but not if there is a sink for the text.
        let text = gstreamer_app::AppSink::builder()
            .caps(&gst::Caps::builder("text/x-raw").build())
            // Delivers each line when it should appear.
            .sync(true)
            // The video starts without waiting for the first line.
            .async_(false)
            .build();
        pipeline.set_property("text-sink", &text);
        // `playbin3` would change the volume in the sound server, whose own value can replace it when
        // the sound starts.
        let volume = gst::ElementFactory::make("volume")
            .build()
            .map_err(|_| Error::new(ErrorKind::MissingPlugin, "GStreamer has no volume plugin"))?;
        pipeline.set_property("audio-filter", audio_filter(&volume));

        let player = Arc::new(Player {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            pipeline,
            volume,
            rgb_for_bt709,
            bt709_for_untagged_hd,
            control: Mutex::new(Control {
                screen: None,
                failed_window: None,
                playing: false,
                speed: 1.0,
                applied_speed: 1.0,
                loaded: false,
                jumping: false,
                live: false,
                buffering: false,
                ended: false,
                failed: false,
                closed: false,
                seeking: None,
                next_seek: None,
                duration: None,
                reported: State::Loading,
            }),
            subtitles: Mutex::default(),
            events: Mutex::default(),
        });
        // A strong reference would be a cycle, because the player owns the pipeline.
        let weak = Arc::downgrade(&player);
        text.set_callbacks(
            gstreamer_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(player) = weak.upgrade() {
                        player.show_line(Line::from_sample(&sample));
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );

        let bus = player.pipeline.bus().expect("playbin3 is a pipeline, which has a bus");
        let listener = Arc::clone(&player);
        let bus = std::thread::Builder::new()
            .name("curiosa-video".into())
            .spawn(move || listener.listen(&bus))
            .map_err(|error| Error::new(ErrorKind::Other, error.to_string()))?;
        let mut video = Self { player, bus: Some(bus), subtitle_file: None };
        if let Some(uri) = subtitles.as_deref() {
            let weak = Arc::downgrade(&video.player);
            let file = File::read(uri, &headers, move |result| {
                let Some(player) = weak.upgrade() else { return };
                match result {
                    Ok(lines) => {
                        player.subtitles().set_file(lines);
                        player.emit(Event::SubtitleTracks);
                    }
                    Err(error) => player.emit(Event::SubtitlesFailed(error)),
                }
            });
            let file = file.map_err(|error| Error::new(ErrorKind::Other, error.to_string()))?;
            video.subtitle_file = Some(file);
        }
        Ok(video)
    }

    /// Plays the video, or starts it again if it ended or failed.
    pub fn play(&self) {
        self.set_playing(true);
    }

    /// Pauses the video.
    pub fn pause(&self) {
        self.set_playing(false);
    }

    fn set_playing(&self, playing: bool) {
        let mut control = self.player.control();
        control.playing = playing;
        if playing {
            if control.failed {
                self.player.prepare_jump(&mut control);
            }
            control.failed = false;
            control.failed_window = None;
            if control.ended {
                control.ended = false;
                control.next_seek = Some(Duration::ZERO);
                self.player.continue_seek(&mut control);
            }
        }
        self.player.apply_state(&mut control);
        self.player.report_state(&mut control);
    }

    /// Goes to a position. The picture is exactly from there, not from the nearest key frame.
    ///
    /// If several calls follow each other quickly, some are skipped.
    pub fn seek(&self, position: Duration) {
        let mut control = self.player.control();
        control.ended = false;
        control.next_seek = Some(position);
        self.player.continue_seek(&mut control);
        self.player.report_state(&mut control);
    }

    /// Sets the speed. 1.0 is normal. The pitch stays the same.
    ///
    /// Speeds outside of 0.1 to 10 are changed to the nearest one that works.
    pub fn set_speed(&self, speed: f64) {
        let mut control = self.player.control();
        control.speed = if speed.is_nan() { 1.0 } else { speed.clamp(0.1, 10.0) };
        self.player.continue_seek(&mut control);
    }

    /// The speed. 1.0 is normal.
    pub fn speed(&self) -> f64 {
        self.player.control().speed
    }

    /// Sets the volume, from 0.0 to 1.0. Half of it also sounds about half as loud.
    ///
    /// This is on top of the volume that the system has for the app.
    pub fn set_volume(&self, volume: f64) {
        let volume = if volume.is_nan() { 0.0 } else { volume.clamp(0.0, 1.0) };
        self.player.volume.set_property("volume", volume.powi(3));
    }

    /// The volume, from 0.0 to 1.0.
    pub fn volume(&self) -> f64 {
        self.player.volume.property::<f64>("volume").cbrt()
    }

    /// Turns the sound off or on, without changing the volume.
    pub fn set_muted(&self, muted: bool) {
        self.player.volume.set_property("mute", muted);
    }

    /// Whether the sound is off.
    pub fn muted(&self) -> bool {
        self.player.volume.property("mute")
    }

    /// Limits the quality of streams that offer several, in bits per second. `None` chooses by the
    /// speed of the connection.
    pub fn set_max_bitrate(&self, limit: Option<u64>) {
        // In kbit/s, where 0 means automatic.
        let limit = limit.map_or(0, |limit| (limit / 1000).clamp(1, u64::MAX / 1000));
        self.player.pipeline.set_property("connection-speed", limit);
    }

    /// What the video is doing.
    pub fn state(&self) -> State {
        self.player.control().state()
    }

    /// How far the video is. While seeking, this is already the new position.
    pub fn position(&self) -> Duration {
        self.player.position(&self.player.control())
    }

    /// The length of the video, if it is known.
    pub fn duration(&self) -> Option<Duration> {
        self.player.control().duration
    }

    /// Where the frames are, once there are any. For playback without copies, this has to be
    /// [`Memory::DmaBuf`].
    pub fn memory(&self) -> Option<Memory> {
        let caps = self.player.caps()?;
        let dma_buf = caps.features(0)?.contains("memory:DMABuf");
        Some(if dma_buf { Memory::DmaBuf } else { Memory::System })
    }

    /// The width and height in pixels, once they are known.
    pub fn size(&self) -> Option<(u32, u32)> {
        let caps = self.player.caps()?;
        let caps = caps.structure(0)?;
        let get = |name| caps.get::<i32>(name).ok()?.try_into().ok();
        Some((get("width")?, get("height")?))
    }

    /// The subtitles that the video offers. They are known some time after loading, and
    /// [`Event::SubtitleTracks`] tells when they change.
    pub fn subtitle_tracks(&self) -> Vec<SubtitleTrack> {
        self.player.subtitles().tracks.clone()
    }

    /// Shows the track with this [`SubtitleTrack::id`], or none.
    pub fn set_subtitles(&self, id: Option<&str>) {
        let position = self.position();
        let mut new_line = false;
        let request = {
            let mut subtitles = self.player.subtitles();
            subtitles.wanted = id.map(Into::into);
            subtitles.requested = false;
            // The current line can be from another track.
            if id.is_some()
                && !subtitles.selected.iter().any(|(selected, _)| Some(&**selected) == id)
            {
                subtitles.line = None;
            }
            if subtitles.shows_file() {
                new_line = subtitles.update_from_file(position);
            }
            subtitles.request()
        };
        if new_line {
            self.player.emit(Event::Subtitle);
        }
        self.player.select_streams(request);
    }

    /// The ID of the track that is shown.
    pub fn subtitles(&self) -> Option<String> {
        self.player.subtitles().wanted.clone()
    }

    /// The text to show at this moment. The widget does this by itself, unless it is told not to.
    pub fn subtitle(&self) -> Option<String> {
        self.subtitle_until().map(|(text, _)| text)
    }

    /// The text to show, and how long it stays if nothing else happens.
    pub(crate) fn subtitle_until(&self) -> Option<(String, Option<Duration>)> {
        let (position, speed, playing) = {
            let control = self.player.control();
            let playing = control.state() == State::Playing;
            (self.player.position(&control), control.speed, playing)
        };
        let subtitles = self.player.subtitles();
        subtitles.wanted.as_ref()?;
        let line = subtitles.line.as_ref()?;
        let Some(end) = line.end else { return Some((line.text.clone(), None)) };
        let left = end.checked_sub(position).filter(|left| !left.is_zero())?;
        Some((line.text.clone(), playing.then(|| left.div_f64(speed))))
    }

    /// Reports what happens to the video. Only one subscription per video gets the events. If nobody
    /// listens, only the last 64 are kept.
    pub fn events(&self) -> iced::Subscription<Event> {
        iced::Subscription::run_with(
            Source { id: self.player.id, player: Arc::downgrade(&self.player) },
            Source::listen,
        )
    }

    pub(crate) fn player(&self) -> &Arc<Player> {
        &self.player
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        {
            let mut control = self.player.control();
            control.closed = true;
            if let Some(screen) = control.screen.take() {
                screen.stage.hide();
            }
        }
        // GStreamer 1.28.9 can deadlock if a video is closed in the moment when it finds out the type
        // of the file: its thread and the one that stops it wait for each other. So another thread stops
        // it, and the app goes on without it if that never ends. Everything that the thread uses
        // belongs to it, also our surface, because the sink owns that.
        let (player, file, bus) = (self.player.clone(), self.subtitle_file.take(), self.bus.take());
        let (finished, wait) = std::sync::mpsc::channel::<()>();
        let stop = move || {
            player.stop();
            drop(file);
            if let Some(bus) = bus {
                let _ = bus.join();
            }
            drop(player);
            drop(finished);
        };
        match std::thread::Builder::new().name("curiosa-video-stop".into()).spawn(stop) {
            // An error means that it finished, or that it takes too long.
            Ok(_) => _ = wait.recv_timeout(STOP),
            Err(_) => self.player.stop(),
        }
        let mut events = self.player.events();
        events.closed = true;
        if let Some(waker) = events.waker.take() {
            waker.wake();
        }
    }
}

impl fmt::Debug for Video {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Video").field("id", &self.player.id).finish_non_exhaustive()
    }
}

impl Control {
    fn state(&self) -> State {
        if self.failed {
            State::Failed
        } else if self.ended {
            State::Ended
        } else if !self.loaded || self.jumping {
            State::Loading
        } else if !self.playing {
            State::Paused
        } else if self.buffering {
            State::Buffering
        } else {
            State::Playing
        }
    }
}

impl Player {
    // A panic elsewhere cannot leave these half changed in a way that matters, so poisoning is
    // ignored.
    fn control(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn events(&self) -> MutexGuard<'_, Events> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn subtitles(&self) -> MutexGuard<'_, Subtitles> {
        self.subtitles.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn show_line(&self, line: Option<Line>) {
        let mut subtitles = self.subtitles();
        if subtitles.shows_file() {
            return;
        }
        subtitles.line = line.filter(|line| !line.text.is_empty());
        if subtitles.wanted.is_some() {
            drop(subtitles);
            self.emit(Event::Subtitle);
        }
    }

    /// Shows the right line of a separate file when each video frame arrives, because only the main
    /// pipeline knows the time.
    fn follow_frames(self: &Arc<Self>, sink: &gst::Element) {
        let Some(pad) = sink.static_pad("sink") else { return };
        let weak = Arc::downgrade(self);
        pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
            if let Some(player) = weak.upgrade()
                && player.subtitles().shows_file()
                && let Some(time) = info.buffer().and_then(|buffer| buffer.pts())
                && let Some(segment) = pad.sticky_event::<gst::event::Segment>(0)
                && let Some(segment) = segment.segment().downcast_ref::<gst::ClockTime>()
                && let Some(position) = segment.to_stream_time(time)
                && player.subtitles().update_from_file(position.into())
            {
                player.emit(Event::Subtitle);
            }
            gst::PadProbeReturn::Ok
        });
    }

    fn select_streams(&self, ids: Option<Vec<String>>) {
        if let Some(ids) = ids {
            let ids = ids.iter().map(String::as_str);
            self.pipeline.send_event(gst::event::SelectStreams::new(ids));
        }
    }

    fn emit(&self, event: Event) {
        let mut events = self.events();
        if events.queue.len() == MAX_EVENTS {
            events.queue.pop_front();
        }
        events.queue.push_back(event);
        if let Some(waker) = events.waker.take() {
            waker.wake();
        }
    }

    fn report_state(&self, control: &mut Control) {
        let state = control.state();
        if !control.keeps_awake()
            && let Some(screen) = &mut control.screen
        {
            screen.awake = None;
        }
        if control.reported != state {
            control.reported = state;
            self.emit(Event::State(state));
        }
    }

    /// Brings GStreamer into the state that the app wants.
    fn apply_state(&self, control: &mut Control) {
        if control.closed || control.failed || control.screen.is_none() {
            return;
        }
        let state = if control.playing && !control.buffering && !control.jumping {
            gst::State::Playing
        } else {
            gst::State::Paused
        };
        // An error also arrives on the bus, with an explanation.
        if let Ok(gst::StateChangeSuccess::NoPreroll) = set_state(&self.pipeline, state) {
            control.live = true;
            // It can't go anywhere else, and only plays.
            if control.jumping {
                self.jumped(control);
            }
        }
    }

    /// Call this before the pipeline starts. If the video doesn't start at its beginning, nothing is
    /// shown until it is there.
    fn prepare_jump(&self, control: &mut Control) {
        control.jumping = control.next_seek.is_some();
        self.show_paused(control, !control.jumping);
    }

    fn jumped(&self, control: &mut Control) {
        control.jumping = false;
        self.show_paused(control, true);
        self.apply_state(control);
    }

    /// Whether the sink shows a picture before the video plays.
    fn show_paused(&self, control: &Control, show: bool) {
        if let Some(screen) = &control.screen {
            screen.sink.set_property("show-preroll-frame", show);
        }
    }

    fn continue_seek(&self, control: &mut Control) {
        if control.closed || !control.loaded || control.seeking.is_some() {
            return;
        }
        // GStreamer changes the speed as a part of seeking.
        let position = match control.next_seek.take() {
            Some(position) => position,
            None if control.speed != control.applied_speed => self.position(control),
            None => return,
        };
        // Before the seek, because the next line can arrive during it.
        self.subtitles().line = None;
        let result = self.pipeline.seek(
            control.speed,
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            gst::ClockTime::try_from(position).unwrap_or(gst::ClockTime::MAX),
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
        match result {
            Ok(()) => {
                control.seeking = Some(position);
                control.applied_speed = control.speed;
            }
            Err(_) => {
                control.speed = control.applied_speed;
                self.emit(Event::NotSeekable);
            }
        }
    }

    fn position(&self, control: &Control) -> Duration {
        // The pipeline would answer with the largest position of all sinks. While it is paused, that
        // is the end of the current subtitle. But only the pipeline knows it if there is no picture.
        let query = || {
            let sink = control.screen.as_ref().map(|screen| &screen.sink);
            sink.and_then(|sink| sink.query_position::<gst::ClockTime>())
                .or_else(|| self.pipeline.query_position())
        };
        control
            .next_seek
            .or(control.seeking)
            .or_else(|| query().map(Duration::from))
            .unwrap_or_default()
    }

    /// Waits until GStreamer's threads for this video have stopped, and ends [`Self::listen`].
    fn stop(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(bus) = self.pipeline.bus() {
            // The bus refuses messages once the pipeline has stopped.
            bus.set_flushing(false);
            let _ = bus.post(gst::message::Application::new(gst::Structure::new_empty(CLOSE)));
        }
    }

    /// `control` does not have to be locked.
    fn update_tracks(&self, collection: &gst::StreamCollection) {
        let changed = {
            let mut subtitles = self.subtitles();
            let old = subtitles.tracks.clone();
            subtitles.set_tracks(collection);
            subtitles.tracks != old
        };
        if changed {
            self.emit(Event::SubtitleTracks);
        }
    }

    fn caps(&self) -> Option<gst::Caps> {
        self.control().screen.as_ref()?.sink.static_pad("sink")?.current_caps()
    }

    /// Handles GStreamer's messages, until the video is dropped.
    fn listen(self: &Arc<Self>, bus: &gst::Bus) {
        use gst::MessageView;

        for message in bus.iter_timed(gst::ClockTime::NONE) {
            if let MessageView::Application(message) = message.view()
                && message.structure().is_some_and(|structure| structure.name() == CLOSE)
            {
                return;
            }
            let mut control = self.control();
            if control.closed {
                continue;
            }
            match message.view() {
                MessageView::AsyncDone(_) => {
                    control.loaded = true;
                    control.seeking = None;
                    if control.jumping && control.next_seek.is_some() {
                        self.show_paused(&control, true);
                    }
                    self.continue_seek(&mut control);
                    if control.jumping && control.seeking.is_none() {
                        self.jumped(&mut control);
                    }
                    self.report_duration(&mut control);
                }
                MessageView::StreamCollection(message) => {
                    let collection = message.stream_collection();
                    self.subtitles().collection = Some(collection.clone());
                    // The language and title can arrive later.
                    let weak = Arc::downgrade(self);
                    collection.connect_stream_notify(Some("tags"), move |collection, _, _| {
                        let Some(player) = weak.upgrade() else { return };
                        let current = player.subtitles().collection.as_ref() == Some(collection);
                        if current {
                            player.update_tracks(collection);
                        }
                    });
                    self.update_tracks(&collection);
                }
                MessageView::StreamsSelected(message) => {
                    let selected = message.streams().filter_map(|stream| {
                        Some((stream.stream_id()?.into(), stream.stream_type()))
                    });
                    let mut subtitles = self.subtitles();
                    subtitles.selected = selected.collect();
                    let request = subtitles.request();
                    drop(subtitles);
                    self.select_streams(request);
                }
                MessageView::DurationChanged(_) => self.report_duration(&mut control),
                MessageView::Buffering(message) if !control.live => {
                    let percent = message.percent();
                    control.buffering = percent < 100;
                    self.apply_state(&mut control);
                    self.emit(Event::Buffering(percent.clamp(0, 100) as u8));
                }
                MessageView::Eos(_) => {
                    // If a seek is waiting, or was faster than this message, this end does not matter
                    // any more.
                    control.ended = control.next_seek.is_none()
                        && control.seeking.is_none()
                        && is_at_end(&control);
                }
                MessageView::ClockLost(_) => {
                    // GStreamer chooses a new clock when it starts again.
                    let _ = self.pipeline.set_state(gst::State::Paused);
                    self.apply_state(&mut control);
                }
                MessageView::Error(message) if !control.failed => {
                    let position = self.position(&control);
                    control.stop();
                    control.failed = true;
                    self.subtitles().stop();
                    // For when the app tries again.
                    control.next_seek = (!position.is_zero()).then_some(position);
                    let _ = self.pipeline.set_state(gst::State::Null);
                    self.emit(Event::Error(Error::from_gstreamer(&message.error())));
                }
                _ => {}
            }
            self.report_state(&mut control);
        }
    }

    fn report_duration(&self, control: &mut Control) {
        let duration = self.pipeline.query_duration::<gst::ClockTime>().map(Duration::from);
        if let Some(duration) = duration
            && control.duration != Some(duration)
        {
            control.duration = Some(duration);
            self.emit(Event::Duration(duration));
        }
    }

    /// Shows the video in a part of a window, from the next frame of the window on.
    ///
    /// Returns whether [`Self::settle`] has to follow after that frame.
    pub fn place(
        self: &Arc<Self>,
        display: &Result<Arc<Display>, Error>,
        window: u64,
        handle: &dyn HasWindowHandle,
        area: Area,
    ) -> bool {
        let mut control = self.control();
        if control.closed || control.failed_window == Some(window) {
            return false;
        }
        if area.visible.is_empty() {
            let Some(screen) = &mut control.screen else { return false };
            if screen.window != window || !screen.visible {
                return false;
            }
            screen.area = area;
            return true;
        }
        if control.screen.as_ref().is_none_or(|screen| screen.window != window) {
            if let Err(error) = self.enter(&mut control, display, window, handle, area) {
                control.failed_window = Some(window);
                control.stop();
                control.failed = true;
                self.emit(Event::Error(error));
                self.report_state(&mut control);
            }
            return false;
        }
        let Some(screen) = &mut control.screen else { return false };
        if screen.visible && screen.area == area {
            return false;
        }
        // This applies immediately, but the hole in the window only changes with the next frame. So
        // the video stays where it is until then, on a black area that also covers the new hole:
        // otherwise the desktop would be visible through it.
        let settled = !screen.visible;
        if settled {
            set_area(&screen.sink, area, area.visible);
            screen.stage.show();
        } else {
            set_area(&screen.sink, screen.area, screen.area.visible.union(area.visible));
            screen.stage.commit();
        }
        screen.area = area;
        screen.visible = true;
        !settled
    }

    /// Moves the video to another window. GStreamer's sink cannot change its window, so this makes a
    /// new one.
    fn enter(
        self: &Arc<Self>,
        control: &mut Control,
        display: &Result<Arc<Display>, Error>,
        window: u64,
        handle: &dyn HasWindowHandle,
        area: Area,
    ) -> Result<(), Error> {
        let display = Arc::clone(display.as_ref().map_err(Clone::clone)?);
        let handle = handle
            .window_handle()
            .map_err(|error| Error::new(ErrorKind::Display, error.to_string()))?;
        let knows_bt709 = display.knows_bt709;
        let stage = Stage::new(display, handle)?;
        let sink = stage.sink()?;
        set_area(&sink, area, area.visible);
        self.follow_frames(&sink);

        if control.screen.is_some() {
            if control.loaded && control.next_seek.is_none() {
                control.next_seek = Some(self.position(control));
            }
            control.stop();
            let _ = self.pipeline.set_state(gst::State::Null);
        }
        self.subtitles().stop();
        let guess = self.bt709_for_untagged_hd;
        let video_sink = if knows_bt709 {
            color::tell(&sink, guess);
            None
        } else if self.rgb_for_bt709 {
            color::rgb_sink(&sink, guess)
        } else {
            None
        };
        self.pipeline.set_property("video-sink", video_sink.as_ref().unwrap_or(&sink));
        stage.show();
        control.screen = Some(Screen { window, stage, sink, area, visible: true, awake: None });
        control.failed_window = None;
        self.prepare_jump(control);
        self.apply_state(control);
        Ok(())
    }

    /// Gives the video its final size and place, after the frame that [`Self::place`] prepared.
    pub fn settle(&self) {
        if let Some(screen) = &mut self.control().screen {
            if screen.area.visible.is_empty() {
                screen.visible = false;
                screen.awake = None;
                screen.stage.hide();
                return;
            }
            set_area(&screen.sink, screen.area, screen.area.visible);
            screen.stage.commit();
        }
    }

    /// Keeps the screen on if the video plays in this window. Called for every frame of the window,
    /// because only then we can use its surface. [`Self::report_state`] stops it.
    pub fn stay_awake(
        &self,
        display: &Result<Arc<Display>, Error>,
        window: u64,
        handle: &dyn HasWindowHandle,
    ) {
        let mut control = self.control();
        if !control.keeps_awake() {
            return;
        }
        if let (Some(screen), Ok(display)) = (&mut control.screen, display)
            && (screen.window, screen.visible, screen.awake.is_none()) == (window, true, true)
            && let Ok(handle) = handle.window_handle()
        {
            // Without it, the video still plays.
            screen.awake = Awake::new(Arc::clone(display), handle).ok();
        }
    }

    /// Hides the video if it is in this window. It keeps playing. The window has to draw over it
    /// before this.
    pub fn hide(&self, window: u64) {
        if let Some(screen) = &mut self.control().screen
            && screen.window == window
            && screen.visible
        {
            screen.visible = false;
            screen.awake = None;
            screen.stage.hide();
        }
    }
}

impl Control {
    /// Whether someone watches this. While it loads too, because it goes on by itself.
    fn keeps_awake(&self) -> bool {
        self.playing && !matches!(self.state(), State::Ended | State::Failed)
    }

    /// Forgets what was true for a running pipeline.
    fn stop(&mut self) {
        self.loaded = false;
        self.jumping = false;
        self.live = false;
        self.buffering = false;
        self.ended = false;
        self.seeking = None;
        self.applied_speed = 1.0;
    }
}

/// Changes the state of a pipeline with a `playbin3` or `uridecodebin3`.
///
/// When it starts, `uridecodebin3` starts its source before its `decodebin3`. If the source is faster,
/// such as a file while the computer is busy, `decodebin3` refuses the data, and the video loads forever
/// (GStreamer's issue 5450, seen in 1.28.9). So this starts `decodebin3` first.
pub(crate) fn set_state(
    pipeline: &impl IsA<gst::Element>,
    state: gst::State,
) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
    let pipeline = pipeline.upcast_ref();
    if state >= gst::State::Paused
        && pipeline.current_state() == gst::State::Null
        && let Some(bin) = pipeline.dynamic_cast_ref::<gst::Bin>()
    {
        // Otherwise the pipeline would take it back to this state on its own way up.
        pipeline.set_state(gst::State::Ready)?;
        let is_decoder = |element: &gst::Element| {
            element.factory().is_some_and(|factory| factory.name() == "decodebin3")
        };
        for decoder in bin.iterate_recurse().into_iter().flatten().filter(is_decoder) {
            decoder.set_state(gst::State::Paused)?;
        }
    }
    pipeline.set_state(state)
}

/// Whether the picture is at its end. After a seek it isn't, but GStreamer can still say so: if the
/// pipeline is on its way back to playing, it keeps the message about the end until it is there.
fn is_at_end(control: &Control) -> bool {
    let pad = control.screen.as_ref().and_then(|screen| screen.sink.static_pad("sink"));
    // The sink's own pad only knows it after the message. Without a picture, nothing is linked.
    let source = pad.and_then(|pad| pad.peer());
    source.is_none_or(|source| source.pad_flags().contains(gst::PadFlags::EOS))
}

/// Changes the volume, and if possible keeps the pitch of voices at other speeds.
fn audio_filter(volume: &gst::Element) -> gst::Element {
    let tempo = || {
        let tempo = gst::ElementFactory::make("scaletempo").build()?;
        let bin = gst::Bin::new();
        bin.add_many([&tempo, volume])?;
        tempo.link(volume)?;
        for (element, name) in [(&tempo, "sink"), (volume, "src")] {
            let pad = element.static_pad(name).expect("audio filters have this pad");
            bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;
        }
        Ok::<_, gst::glib::BoolError>(bin.upcast())
    };
    tempo().unwrap_or_else(|_| volume.clone())
}

/// Changes the place of the video, and shows only this part of the window. It applies when the stage
/// commits.
fn set_area(sink: &gst::Element, area: Area, part: Rect) {
    let Some(overlay) = sink.dynamic_cast_ref::<gstreamer_video::VideoOverlay>() else { return };
    let Rect { x, y, width, height } = part;
    let _ = if sink.has_property_with_type("render-clip", gst::Array::static_type()) {
        // This only applies together with the rectangle.
        sink.set_property("render-clip", gst::Array::new([x, y, width, height]));
        let Rect { x, y, width, height } = area.video;
        overlay.set_render_rectangle(x, y, width, height)
    } else {
        overlay.set_render_rectangle(x, y, width, height)
    };
}

struct Source {
    id: u64,
    player: Weak<Player>,
}

impl Hash for Source {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl Source {
    fn listen(&self) -> impl Stream<Item = Event> + use<> {
        let player = Weak::clone(&self.player);
        iced::futures::stream::poll_fn(move |context| {
            let Some(player) = player.upgrade() else { return Poll::Ready(None) };
            let mut events = player.events();
            if let Some(event) = events.queue.pop_front() {
                return Poll::Ready(Some(event));
            }
            if events.closed {
                return Poll::Ready(None);
            }
            events.waker = Some(context.waker().clone());
            Poll::Pending
        })
    }
}
