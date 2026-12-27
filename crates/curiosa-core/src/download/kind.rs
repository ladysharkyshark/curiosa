//! What kind of video a file is.

use std::fs::File;
use std::io::{Read, Seek};

/// How much of a file says what it is.
pub const START: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp4,
    QuickTime,
    Matroska,
    WebM,
    Avi,
    Asf,
    Mpeg,
    MpegTs,
}

impl Kind {
    /// Looks at the start of a file, which has at least [`START`] bytes. `None` if it is no video, such
    /// as a page that says what is wrong.
    pub fn of(start: &[u8]) -> Option<Self> {
        match start {
            [_, _, _, _, b'f', b't', b'y', b'p', b'q', b't', b' ', b' ', ..] => {
                Some(Self::QuickTime)
            }
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some(Self::Mp4),
            // Old files of QuickTime start with any of these.
            [_, _, _, _, kind @ ..]
                if ["moov", "mdat", "wide", "free", "skip", "pnot"]
                    .iter()
                    .any(|name| kind.starts_with(name.as_bytes())) =>
            {
                Some(Self::QuickTime)
            }
            [0x1a, 0x45, 0xdf, 0xa3, rest @ ..] => {
                // The header says which one it is, within the first bytes.
                let rest = &rest[..rest.len().min(64)];
                let webm = rest.windows(4).any(|text| text == b"webm");
                Some(if webm { Self::WebM } else { Self::Matroska })
            }
            [b'R', b'I', b'F', b'F', _, _, _, _, b'A', b'V', b'I', b' ', ..] => Some(Self::Avi),
            [0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, ..] => Some(Self::Asf),
            [0, 0, 1, 0xba | 0xb3, ..] => Some(Self::Mpeg),
            [0x47, ..] => Some(Self::MpegTs),
            _ => None,
        }
    }

    /// Looks at a file, and leaves its position at the start.
    pub fn of_file(file: &mut File) -> std::io::Result<Option<Self>> {
        file.rewind()?;
        let mut start = Vec::new();
        file.take(64).read_to_end(&mut start)?;
        file.rewind()?;
        Ok(Self::of(&start))
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::QuickTime => "mov",
            Self::Matroska => "mkv",
            Self::WebM => "webm",
            Self::Avi => "avi",
            Self::Asf => "wmv",
            Self::Mpeg => "mpg",
            Self::MpegTs => "ts",
        }
    }

    /// Whether we can write a title into it.
    pub fn has_tags(self) -> bool {
        self == Self::Mp4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_videos() {
        let matroska = |name: &str| {
            [b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84", name.as_bytes()].concat()
        };
        for (start, kind) in [
            (b"\0\0\0\x20ftypisom".to_vec(), Kind::Mp4),
            (b"\0\0\0\x14ftypqt  ".to_vec(), Kind::QuickTime),
            (b"\0\0\0\x08wide\0\0\0\0".to_vec(), Kind::QuickTime),
            (matroska("webm"), Kind::WebM),
            (matroska("matroska"), Kind::Matroska),
            (b"RIFF\0\0\0\0AVI ".to_vec(), Kind::Avi),
            (b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\0\xaa".to_vec(), Kind::Asf),
            (b"\0\0\x01\xba\x44\0\x04\0\x04\x01\0\0".to_vec(), Kind::Mpeg),
            (b"\x47\x40\x11\x10\0\0\0\0\0\0\0\0".to_vec(), Kind::MpegTs),
        ] {
            assert_eq!(Kind::of(&start), Some(kind));
        }
        for start in
            [&b"<!DOCTYPE html>"[..], b"{\"error\":\"not found\"}", b"RIFF\0\0\0\0WEBP", b""]
        {
            assert_eq!(Kind::of(start), None);
        }
    }
}
