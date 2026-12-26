use crate::types::{Codec, Protocol, Quality, Stream};

/// Sorts streams, the one to try first at the front.
///
/// AV1 comes first. Then come files, because GStreamer 1.28 loses key frames of some H.264 in HLS
/// (see step 2 in the roadmap).
pub fn sort(streams: &mut [Stream]) {
    streams.sort_by_key(|stream| {
        let height = match stream.quality {
            Quality::Adaptive => u32::MAX,
            Quality::Height(height) => height,
        };
        let av1 = stream.codec == Some(Codec::Av1);
        std::cmp::Reverse((av1, stream.protocol == Protocol::File, height))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_av1_then_files_then_height() {
        let stream = |protocol, quality, codec| Stream {
            url: String::new(),
            protocol,
            quality,
            codec,
            headers: vec![],
        };
        let expected = vec![
            stream(Protocol::Hls, Quality::Adaptive, Some(Codec::Av1)),
            stream(Protocol::File, Quality::Height(720), Some(Codec::H264)),
            stream(Protocol::File, Quality::Height(480), None),
            stream(Protocol::Hls, Quality::Adaptive, Some(Codec::H264)),
            stream(Protocol::Hls, Quality::Height(1080), Some(Codec::H264)),
        ];
        let mut streams = expected.clone();
        streams.reverse();
        sort(&mut streams);
        assert_eq!(streams, expected);
    }
}
