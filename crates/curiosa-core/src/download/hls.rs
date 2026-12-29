//! Reads HLS playlists, as far as downloads need them.

use std::ops::Range;

use url::Url;

use crate::types::Codec;

#[derive(Debug, PartialEq)]
pub enum Playlist {
    /// Several qualities.
    Main(Vec<Variant>),
    /// The parts of one quality.
    Parts(Parts),
}

/// One quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub url: Url,
    /// Such as 1080, also for videos that are higher than wide.
    pub height: Option<u32>,
    pub bandwidth: u64,
    pub codec: Option<Codec>,
    /// If the sound is separate.
    pub audio: Option<Url>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Parts {
    /// Everything that has to be written one after another.
    pub parts: Vec<Part>,
    pub milliseconds: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub url: Url,
    /// If it is only a part of the file.
    pub range: Option<Range<u64>>,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum HlsError {
    #[error("this is no playlist")]
    NoPlaylist,
    #[error("the video is encrypted")]
    Encrypted,
}

/// `url` is where the playlist is from.
pub fn parse(url: &Url, text: &str) -> Result<Playlist, HlsError> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next().map(|line| line.trim_start_matches('\u{feff}')) != Some("#EXTM3U") {
        return Err(HlsError::NoPlaylist);
    }
    let lines: Vec<_> = lines.collect();
    let playlist = if lines.iter().any(|line| line.starts_with("#EXT-X-STREAM-INF:")) {
        Playlist::Main(variants(url, &lines))
    } else {
        Playlist::Parts(parts(url, &lines)?)
    };
    match &playlist {
        Playlist::Main(variants) if variants.is_empty() => Err(HlsError::NoPlaylist),
        Playlist::Parts(parts) if parts.parts.is_empty() => Err(HlsError::NoPlaylist),
        _ => Ok(playlist),
    }
}

fn variants(url: &Url, lines: &[&str]) -> Vec<Variant> {
    let audio = |group: &str| {
        let media = lines.iter().filter_map(|line| line.strip_prefix("#EXT-X-MEDIA:"));
        let media = media.filter(|media| {
            attribute(media, "TYPE") == Some("AUDIO") && attribute(media, "GROUP-ID") == Some(group)
        });
        // The usual language comes first.
        let media = media.max_by_key(|media| attribute(media, "DEFAULT") == Some("YES"))?;
        // Without an address, it is in the same file as the picture.
        url.join(attribute(media, "URI")?).ok()
    };
    let mut variants = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(info) = line.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
        let address = lines[index + 1..].iter().find(|line| !line.starts_with('#'));
        let Some(address) = address.and_then(|address| url.join(address).ok()) else { continue };
        let size = attribute(info, "RESOLUTION").and_then(|size| size.split_once('x'));
        let height = size
            .and_then(|(width, height)| Some(width.parse::<u32>().ok()?.min(height.parse().ok()?)));
        let codec = attribute(info, "CODECS").and_then(|codecs| {
            codecs.split(',').find_map(|codec| match codec.trim().split('.').next()? {
                "avc1" | "avc3" => Some(Codec::H264),
                "hvc1" | "hev1" => Some(Codec::H265),
                "vp09" => Some(Codec::Vp9),
                "av01" => Some(Codec::Av1),
                _ => None,
            })
        });
        variants.push(Variant {
            url: address,
            height,
            bandwidth: attribute(info, "BANDWIDTH").and_then(|n| n.parse().ok()).unwrap_or(0),
            codec,
            audio: attribute(info, "AUDIO").and_then(audio),
        });
    }
    variants
}

fn parts(url: &Url, lines: &[&str]) -> Result<Parts, HlsError> {
    let mut parts = Parts::default();
    let mut range = None;
    // Where the next range starts, if it doesn't say so.
    let mut end = 0;
    let parse_range = |text: &str, end: u64| {
        let (length, start) = text.split_once('@').unwrap_or((text, ""));
        let start = start.parse().unwrap_or(end);
        Some(start..start.checked_add(length.parse().ok()?)?)
    };
    for line in lines {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let seconds = info.split(',').next().and_then(|time| time.trim().parse::<f64>().ok());
            let time = (seconds.unwrap_or(0.0).max(0.0) * 1000.0).round() as u64;
            parts.milliseconds = parts.milliseconds.saturating_add(time);
        } else if let Some(text) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = parse_range(text, end);
        } else if let Some(key) = line.strip_prefix("#EXT-X-KEY:") {
            if attribute(key, "METHOD") != Some("NONE") {
                return Err(HlsError::Encrypted);
            }
        } else if let Some(map) = line.strip_prefix("#EXT-X-MAP:") {
            // The start of the file, which goes before the first part.
            let address = attribute(map, "URI").and_then(|address| url.join(address).ok());
            let url = address.ok_or(HlsError::NoPlaylist)?;
            let range = attribute(map, "BYTERANGE").and_then(|text| parse_range(text, 0));
            parts.parts.push(Part { url, range });
        } else if !line.starts_with('#') {
            let url = url.join(line).map_err(|_| HlsError::NoPlaylist)?;
            end = range.as_ref().map_or(0, |range| range.end);
            parts.parts.push(Part { url, range: range.take() });
        }
    }
    Ok(parts)
}

/// Finds one in a list like `BANDWIDTH=1000,CODECS="a,b"`.
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = list;
    loop {
        let (key, value) = rest.split_once('=')?;
        let (value, next) = match value.strip_prefix('"') {
            Some(value) => value.split_once('"')?,
            None => value.split_at(value.find(',').unwrap_or(value.len())),
        };
        if key.trim() == name {
            return Some(value);
        }
        rest = next.trim_start_matches([',', ' ']);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Playlist, HlsError> {
        super::parse(&Url::parse("https://example.com/video/main.m3u8?key=1").unwrap(), text)
    }

    fn url(path: &str) -> Url {
        Url::parse("https://example.com").unwrap().join(path).unwrap()
    }

    #[test]
    fn reads_qualities() {
        let text = "#EXTM3U\r\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"x\",URI=\"other.m3u8\"\r\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"y\",DEFAULT=YES,URI=\"sound.m3u8\"\r\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1000,CODECS=\"mp4a.40.2,av01.0.08M.08\",RESOLUTION=1920x1080,\
            AUDIO=\"a\"\r\nhd.m3u8\r\n\
            #EXT-X-STREAM-INF:RESOLUTION=480x854,BANDWIDTH=500\r\n/low.m3u8?a=1\r\n";
        let expected = vec![
            Variant {
                url: url("/video/hd.m3u8"),
                height: Some(1080),
                bandwidth: 1000,
                codec: Some(Codec::Av1),
                audio: Some(url("/video/sound.m3u8")),
            },
            Variant {
                url: url("/low.m3u8?a=1"),
                height: Some(480),
                bandwidth: 500,
                codec: None,
                audio: None,
            },
        ];
        assert_eq!(parse(text), Ok(Playlist::Main(expected)));
    }

    #[test]
    fn reads_parts() {
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n#EXT-X-MAP:URI=\"init.mp4\"\n\
            #EXTINF:4.004,\n1.m4s\n#EXTINF:2,title\n#EXT-X-BYTERANGE:100@50\nall.m4s\n\
            #EXTINF:2\n#EXT-X-BYTERANGE:10\nall.m4s\n#EXT-X-ENDLIST\n";
        let part = |path, range| Part { url: url(path), range };
        let expected = Parts {
            parts: vec![
                part("/video/init.mp4", None),
                part("/video/1.m4s", None),
                part("/video/all.m4s", Some(50..150)),
                part("/video/all.m4s", Some(150..160)),
            ],
            milliseconds: 8004,
        };
        assert_eq!(parse(text), Ok(Playlist::Parts(expected)));
    }

    #[test]
    fn survives_huge_numbers() {
        let max = u64::MAX;
        let text = format!(
            "#EXTM3U\n#EXTINF:1e300,\n#EXT-X-BYTERANGE:{max}@{max}\n1.ts\n#EXTINF:1e300,\n2.ts\n"
        );
        let Ok(Playlist::Parts(parts)) = parse(&text) else { panic!("it has parts") };
        assert_eq!(parts.milliseconds, max);
        assert!(parts.parts.iter().all(|part| part.range.is_none()));
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert_eq!(parse("<html>"), Err(HlsError::NoPlaylist));
        assert_eq!(parse(""), Err(HlsError::NoPlaylist));
        assert_eq!(parse("#EXTM3U\n#EXT-X-ENDLIST\n"), Err(HlsError::NoPlaylist));
        let key = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:1,\n1.ts\n";
        assert_eq!(parse(key), Err(HlsError::Encrypted));
    }
}
