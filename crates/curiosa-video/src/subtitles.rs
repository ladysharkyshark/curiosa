//! GStreamer would draw subtitles into the video frames, for which they have to leave the GPU. So we
//! only take the text from it, and the widget draws that.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::player::{Error, Headers, set_state};

/// Subtitles that a video offers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SubtitleTrack {
    /// Identifies it for [`Video::set_subtitles`](crate::Video::set_subtitles). It can be
    /// different every time the video is loaded, so remember the language instead.
    pub id: String,
    /// The language as an ISO 639 code, such as `en`.
    pub language: Option<String>,
    /// The title that the file gives it.
    pub title: Option<String>,
}

/// The ID of the track from a separate file.
pub(crate) const FILE: &str = "file";

#[derive(Default)]
pub(crate) struct Subtitles {
    /// The lines of the separate file, in order.
    pub file: Vec<Line>,
    /// All streams of the video, once they are known.
    pub collection: Option<gst::StreamCollection>,
    pub tracks: Vec<SubtitleTrack>,
    /// The IDs of all streams that GStreamer is playing.
    pub selected: Vec<(String, gst::StreamType)>,
    /// The track that the app wants to see.
    pub wanted: Option<String>,
    /// Whether GStreamer was already asked for that track. It can refuse.
    pub requested: bool,
    pub line: Option<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub text: String,
    pub start: Duration,
    /// Without one, it stays until the next line.
    pub end: Option<Duration>,
}

impl Subtitles {
    /// Forgets what was true for a running pipeline. The track is requested again in the next one.
    pub fn stop(&mut self) {
        self.line = None;
        self.selected.clear();
        self.requested = false;
    }

    /// Takes over the tracks of the video. The one from a separate file stays.
    pub fn set_tracks(&mut self, collection: &gst::StreamCollection) {
        self.tracks.retain(|track| track.id == FILE);
        let tracks: Vec<_> = collection
            .iter()
            .filter(|stream| stream.stream_type().contains(gst::StreamType::TEXT))
            .filter_map(|stream| {
                let tags = stream.tags();
                let tags = tags.as_ref();
                Some(SubtitleTrack {
                    id: stream.stream_id()?.into(),
                    language: tags
                        .and_then(|tags| tags.get::<gst::tags::LanguageCode>())
                        .map(|language| language.get().into()),
                    title: tags
                        .and_then(|tags| tags.get::<gst::tags::Title>())
                        .map(|title| title.get().into()),
                })
            })
            .collect();
        self.tracks.splice(..0, tracks);
    }

    pub fn set_file(&mut self, mut lines: Vec<Line>) {
        lines.sort_by_key(|line| line.start);
        self.file = lines;
        self.tracks.push(SubtitleTrack { id: FILE.into(), language: None, title: None });
    }

    pub fn shows_file(&self) -> bool {
        self.wanted.as_deref() == Some(FILE)
    }

    /// Takes the line for this position from the separate file. Returns whether there is a new one.
    pub fn update_from_file(&mut self, position: Duration) -> bool {
        let line = line_at(&self.file, position);
        let new = line.is_some() && line != self.line;
        self.line = line;
        new
    }

    /// The streams to ask GStreamer for, if it does not play the wanted subtitles yet.
    pub fn request(&mut self) -> Option<Vec<String>> {
        let wanted = self.wanted.as_ref().filter(|wanted| *wanted != FILE)?;
        let missing = !self.selected.iter().any(|(id, _)| id == wanted);
        let exists = self.tracks.iter().any(|track| track.id == *wanted);
        if !missing || !exists || self.requested || self.selected.is_empty() {
            return None;
        }
        self.requested = true;
        let others = self.selected.iter().filter(|(_, kind)| !kind.contains(gst::StreamType::TEXT));
        Some(others.map(|(id, _)| id).chain([wanted]).cloned().collect())
    }
}

impl Line {
    pub fn from_sample(sample: &gst::Sample) -> Option<Self> {
        let buffer = sample.buffer()?;
        let text = buffer.map_readable().ok()?;
        let text = String::from_utf8_lossy(&text);
        let text = text.trim_end_matches('\0').trim();
        let markup = sample
            .caps()
            .and_then(|caps| caps.structure(0)?.get::<String>("format").ok())
            .is_some_and(|format| format == "pango-markup");
        let text = if markup { without_markup(text) } else { text.into() };

        let segment = sample.segment()?.downcast_ref::<gst::ClockTime>()?;
        let time = |time| segment.to_stream_time(time).map(Duration::from);
        let start = buffer.pts()?;
        let end = buffer.duration().and_then(|duration| time(start + duration));
        Some(Self { text, start: time(start).unwrap_or_default(), end })
    }
}

/// Lines can overlap. Then this is all of them, until the first one ends or another one starts.
fn line_at(lines: &[Line], position: Duration) -> Option<Line> {
    let started = lines.partition_point(|line| line.start <= position);
    let mut current = lines[..started]
        .iter()
        .filter(|line| !line.text.is_empty() && line.end.is_none_or(|end| end > position));
    let mut all = current.next()?.clone();
    for line in current {
        all.text.push('\n');
        all.text.push_str(&line.text);
        all.start = line.start;
        all.end = all.end.into_iter().chain(line.end).min();
    }
    Some(all)
}

/// Reads a file with subtitles, until it is dropped.
///
/// GStreamer's `playbin3` can do this too, but if the file is missing, or the video is closed at a
/// bad moment, it waits for itself forever (seen in GStreamer 1.28.9).
pub(crate) struct File(gst::Pipeline);

impl File {
    /// `done` is called once, on another thread or on this one.
    pub fn read(
        uri: &str,
        headers: &Headers,
        done: impl FnOnce(Result<Vec<Line>, Error>) + Send + 'static,
    ) -> Result<Self, gst::glib::BoolError> {
        let caps = gst::Caps::new_empty_simple("text/x-raw");
        let source = gst::ElementFactory::make("uridecodebin3")
            .property("uri", uri)
            .property("caps", &caps)
            .build()?;
        headers.send_from(&source);
        let sink = gstreamer_app::AppSink::builder().caps(&caps).sync(false).build();
        let pipeline = gst::Pipeline::new();
        pipeline.add_many([&source, sink.upcast_ref()])?;

        let pad = sink.static_pad("sink").expect("an appsink has this pad");
        source.connect_pad_added(move |_, source| {
            // A file can only have one track here, and the others are not linked.
            let _ = source.link(&pad);
        });
        let lines = Arc::new(Mutex::new(Vec::new()));
        let new_lines = Arc::clone(&lines);
        sink.set_callbacks(
            gstreamer_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Ok(mut lines) = new_lines.lock() {
                        lines.extend(Line::from_sample(&sample));
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let done = Mutex::new(Some(done));
        let bus = pipeline.bus().expect("a pipeline has a bus");
        bus.set_sync_handler(move |_, message| {
            let result = match message.view() {
                gst::MessageView::Eos(_) => Ok(lines
                    .lock()
                    .map(|mut lines| std::mem::take(&mut *lines))
                    .unwrap_or_default()),
                gst::MessageView::Error(message) => Err(Error::from_gstreamer(&message.error())),
                _ => return gst::BusSyncReply::Drop,
            };
            let done = done.lock().ok().and_then(|mut done| done.take());
            if let Some(done) = done {
                done(result);
            }
            gst::BusSyncReply::Drop
        });
        // An error also arrives as a message, with an explanation.
        let _ = set_state(&pipeline, gst::State::Playing);
        Ok(Self(pipeline))
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

/// Removes tags such as `<i>`, and replaces entities such as `&amp;`.
fn without_markup(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len());
    let mut rest = markup;
    while let Some(start) = rest.find(['<', '&']) {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = if rest.starts_with('<') { '>' } else { ';' };
        let Some(length) = rest.find(end) else { break };
        let token = &rest[1..length];
        let character = match token {
            _ if end == '>' => None,
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => token
                .strip_prefix("#x")
                .map(|code| u32::from_str_radix(code, 16))
                .or_else(|| token.strip_prefix('#').map(str::parse))
                .and_then(|code| char::from_u32(code.ok()?)),
        };
        text.extend(character);
        rest = &rest[length + 1..];
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_can_overlap() {
        let time = Duration::from_secs;
        let line = |text: &str, start, end| Line {
            text: text.into(),
            start: time(start),
            end: Some(time(end)),
        };
        let lines = [line("a", 1, 5), line("b", 2, 3), line("c", 7, 8)];
        assert_eq!(line_at(&lines, time(0)), None);
        assert_eq!(line_at(&lines, time(1)), Some(line("a", 1, 5)));
        assert_eq!(line_at(&lines, time(2)), Some(line("a\nb", 2, 3)));
        assert_eq!(line_at(&lines, time(3)), Some(line("a", 1, 5)));
        assert_eq!(line_at(&lines, time(5)), None);
        assert_eq!(line_at(&lines, time(7)), Some(line("c", 7, 8)));
    }

    #[test]
    fn markup() {
        assert_eq!(without_markup("plain"), "plain");
        assert_eq!(without_markup("<i>Hello</i> &amp; <b>bye</b>"), "Hello & bye");
        assert_eq!(without_markup("&lt;i&gt; &#39;&#x41;&#39;"), "<i> 'A'");
        // Damaged markup stays readable.
        assert_eq!(without_markup("1 < 2"), "1 < 2");
        assert_eq!(without_markup("é <u>ü"), "é ü");
    }
}
