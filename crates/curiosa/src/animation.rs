//! Animated pictures, which some sites have as previews.

use std::fmt;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, ImageDecoder};

use crate::pictures;

/// All frames are in memory while the preview plays. This is about 40 seconds with 15 per second.
const MAX_FRAMES: usize = 600;
const MAX_BYTES: usize = 256 << 20;
/// Browsers treat shorter ones as mistakes too.
const SHORTEST: Duration = Duration::from_millis(20);

/// Plays again and again.
#[derive(Clone, Debug)]
pub struct Animation {
    /// Each with the time at which it ends.
    frames: Arc<[(Handle, Duration)]>,
    started: Instant,
    /// The shortest time between two frames.
    tick: Duration,
}

impl Animation {
    /// A long one ends early.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let text = |error: image::ImageError| error.to_string();
        let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(text)?;
        decoder.set_limits(pictures::limits()).map_err(text)?;
        if !decoder.has_animation() {
            return Err("the picture isn't animated".into());
        }
        let (mut frames, mut end) = (Vec::new(), Duration::ZERO);
        let (mut tick, mut bytes) = (Duration::MAX, 0);
        for frame in decoder.into_frames().take(MAX_FRAMES) {
            let frame = match frame {
                Ok(frame) => frame,
                // The start is better than nothing.
                Err(_) if !frames.is_empty() => break,
                Err(error) => return Err(text(error)),
            };
            let length = Duration::from(frame.delay()).max(SHORTEST);
            let picture = pictures::shrink(frame.into_buffer().into());
            bytes += picture.as_raw().len();
            if bytes > MAX_BYTES {
                break;
            }
            end += length;
            tick = tick.min(length);
            let (width, height) = picture.dimensions();
            frames.push((Handle::from_rgba(width, height, picture.into_raw()), end));
        }
        if frames.is_empty() {
            return Err("the animation is empty".into());
        }
        Ok(Self { frames: frames.into(), started: Instant::now(), tick })
    }

    /// Plays from the start.
    pub fn start(&self) -> Self {
        Self { started: Instant::now(), ..self.clone() }
    }

    /// The picture for now.
    pub fn frame(&self) -> &Handle {
        self.at(self.started.elapsed())
    }

    fn at(&self, time: Duration) -> &Handle {
        let end = self.frames[self.frames.len() - 1].1;
        let time = Duration::from_nanos((time.as_nanos() % end.as_nanos()) as u64);
        &self.frames[self.frames.partition_point(|(_, end)| *end <= time)].0
    }

    /// How often to draw it.
    pub fn tick(&self) -> Duration {
        self.tick
    }
}

/// For the log.
impl fmt::Display for Animation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.frames[self.frames.len() - 1].1.as_secs_f64();
        write!(f, "{} pictures in {seconds:.1} s", self.frames.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red, green and blue, for 100, 200 and 100 ms. Made with FFmpeg.
    const COLOURS: &[u8] = include_bytes!("../tests/colours.webp");

    fn colour(handle: &Handle) -> usize {
        let Handle::Rgba { pixels, .. } = handle else { unreachable!() };
        (0..3).max_by_key(|&index| pixels[index]).unwrap()
    }

    #[test]
    fn plays_again_and_again() {
        let animation = Animation::decode(COLOURS).unwrap();
        assert_eq!(animation.tick(), Duration::from_millis(100));
        for (time, expected) in [(0, 0), (99, 0), (100, 1), (299, 1), (300, 2), (400, 0), (550, 1)]
        {
            let frame = animation.at(Duration::from_millis(time));
            assert_eq!(colour(frame), expected, "after {time} ms");
        }
    }

    #[test]
    fn a_damaged_one_plays_what_is_there() {
        assert!(Animation::decode(b"").is_err());
        assert!(Animation::decode(&COLOURS[..40]).is_err());
        for end in 0..COLOURS.len() {
            // It must not crash, whatever is missing.
            let _ = Animation::decode(&COLOURS[..end]);
        }
    }
}
