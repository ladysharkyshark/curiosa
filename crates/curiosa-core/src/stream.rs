use std::cmp::Reverse;
use std::fmt;

use crate::l10n;
use crate::types::{Codec, Protocol, Quality, Stream};

/// Sorts streams, the one to try first at the front.
///
/// AV1 comes first, then automatic quality, and then files, because everything can seek in them.
pub fn sort(streams: &mut [Stream]) {
    streams.sort_by_key(|stream| {
        let height = match stream.quality {
            Quality::Adaptive => u32::MAX,
            Quality::Height(height) => height,
        };
        let av1 = stream.codec == Some(Codec::Av1);
        let adaptive = stream.quality == Quality::Adaptive;
        Reverse((av1, adaptive, stream.protocol == Protocol::File, height))
    });
}

/// Moves streams to the end that this device can only decode slowly.
pub fn avoid(streams: &mut [Stream], slow: &[Codec]) {
    streams.sort_by_key(|stream| stream.codec.is_some_and(|codec| slow.contains(&codec)));
}

/// The stream to start with, as an index. With a limit, the best one that is not better than it, or
/// else the worst one. Without one, the first.
pub fn best_stream(streams: &[Stream], max_height: Option<u32>) -> usize {
    let Some(max) = max_height else { return 0 };
    let heights = streams.iter().enumerate().filter_map(|(index, stream)| match stream.quality {
        Quality::Height(height) => Some((index, height)),
        Quality::Adaptive => None,
    });
    // Of several with the same height, the first one is preferred.
    let best = heights.clone().filter(|(_, height)| *height <= max);
    let best = best.min_by_key(|(_, height)| Reverse(*height));
    best.or_else(|| heights.min_by_key(|(_, height)| *height)).map_or(0, |(index, _)| index)
}

/// A stream in the menu for the quality.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityChoice {
    /// Its index in the list of streams.
    pub stream: usize,
    /// Such as `Automatic` or `1080p`. With the codec, if there are several.
    pub name: String,
    /// Whether the player chooses the height by itself.
    pub automatic: bool,
}

impl QualityChoice {
    /// What it is called while it plays this height, such as `Automatic, 1080p`.
    pub fn now(&self, height: u32) -> String {
        if self.automatic && height > 0 {
            l10n().automatic_now(self.name.as_str(), height)
        } else {
            self.name.clone()
        }
    }
}

impl fmt::Display for QualityChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Automatic first, and then the best quality. If several look the same, only the one that we prefer.
pub fn quality_menu(streams: &[Stream]) -> Vec<QualityChoice> {
    let mut indexes: Vec<_> = (0..streams.len()).collect();
    indexes.sort_by_key(|&index| match streams[index].quality {
        Quality::Adaptive => Reverse(u32::MAX),
        Quality::Height(height) => Reverse(height),
    });
    let mut choices: Vec<QualityChoice> = Vec::new();
    for choice in indexes.into_iter().map(|index| choice(streams, index)) {
        if !choices.iter().any(|other| other.name == choice.name) {
            choices.push(choice);
        }
    }
    choices
}

fn choice(streams: &[Stream], index: usize) -> QualityChoice {
    let stream = &streams[index];
    let mut name = match stream.quality {
        Quality::Adaptive => l10n().automatic(),
        // Some sites don't know it for every video.
        Quality::Height(0) => l10n().original(),
        Quality::Height(height) => l10n().height(height),
    };
    if streams.iter().filter(|other| other.quality == stream.quality).count() > 1 {
        name += match stream.codec {
            Some(Codec::H264) => " H.264",
            Some(Codec::H265) => " H.265",
            Some(Codec::Vp9) => " VP9",
            Some(Codec::Av1) => " AV1",
            None => "",
        };
    }
    QualityChoice { stream: index, name, automatic: stream.quality == Quality::Adaptive }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hls(quality: Quality, codec: Codec) -> Stream {
        Stream {
            url: String::new(),
            protocol: Protocol::Hls,
            quality,
            codec: Some(codec),
            headers: vec![],
        }
    }

    #[test]
    fn menu_for_the_quality() {
        let streams = [
            hls(Quality::Adaptive, Codec::Av1),
            hls(Quality::Height(480), Codec::H264),
            hls(Quality::Height(720), Codec::H264),
            hls(Quality::Height(720), Codec::H264),
            hls(Quality::Adaptive, Codec::H264),
        ];
        let choices = quality_menu(&streams);
        let found: Vec<_> = choices.iter().map(|c| (c.stream, c.name.as_str())).collect();
        let expected =
            [(0, "Automatic AV1"), (4, "Automatic H.264"), (2, "720p H.264"), (1, "480p")];
        assert_eq!(found, expected);
        let now: Vec<_> = choices.iter().map(|choice| choice.now(720)).collect();
        assert_eq!(now[1..3], ["Automatic H.264, 720p", "720p H.264"]);
        assert_eq!(choices[1].now(0), "Automatic H.264", "it isn't known yet");
    }

    #[test]
    fn starts_with_the_quality_from_the_settings() {
        let streams = [
            hls(Quality::Adaptive, Codec::Av1),
            hls(Quality::Height(480), Codec::H264),
            hls(Quality::Height(1080), Codec::H264),
            hls(Quality::Height(720), Codec::Av1),
            hls(Quality::Height(720), Codec::H264),
        ];
        assert_eq!(best_stream(&streams, None), 0);
        assert_eq!(best_stream(&streams, Some(2160)), 2);
        assert_eq!(best_stream(&streams, Some(900)), 3);
        assert_eq!(best_stream(&streams, Some(240)), 1);
        assert_eq!(best_stream(&streams[..1], Some(240)), 0);
    }

    #[test]
    fn prefers_av1_then_automatic_then_files_then_height() {
        let stream = |protocol, quality, codec| Stream {
            url: String::new(),
            protocol,
            quality,
            codec,
            headers: vec![],
        };
        let expected = vec![
            stream(Protocol::Hls, Quality::Adaptive, Some(Codec::Av1)),
            stream(Protocol::Hls, Quality::Adaptive, Some(Codec::H264)),
            stream(Protocol::File, Quality::Height(720), Some(Codec::H264)),
            stream(Protocol::File, Quality::Height(480), None),
            stream(Protocol::Hls, Quality::Height(1080), Some(Codec::H264)),
        ];
        let mut streams = expected.clone();
        streams.reverse();
        sort(&mut streams);
        assert_eq!(streams, expected);
        avoid(&mut streams, &[Codec::Av1]);
        assert_eq!(streams[..4], expected[1..]);
        assert_eq!(streams[4], expected[0]);
    }
}
