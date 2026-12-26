//! Writes what is known about a video into its file, as iTunes does. Most players can show that.

use std::path::Path;

use mp4ameta::{Img, Tag};

use crate::types::{Timestamp, Video};

/// `picture` is only used if it is a JPEG or PNG file.
pub fn write(file: &Path, video: &Video, picture: Option<Vec<u8>>) -> mp4ameta::Result<()> {
    let mut tag = Tag::read_from_path(file)?;
    tag.set_title(&video.item.title);
    let performers = video.performers.iter().chain(match video.performers.is_empty() {
        true => &video.item.creator,
        false => &None,
    });
    // As one text, because many programs only show the first of several.
    let performers: Vec<_> = performers.map(|performer| performer.name.as_str()).collect();
    if !performers.is_empty() {
        tag.set_artist(performers.join(", "));
    }
    if !video.tags.is_empty() {
        tag.set_genre(video.tags.join(", "));
    }
    if let Some(description) = &video.description {
        tag.set_description(description);
    }
    // Where yt-dlp has it too.
    tag.set_comment(&video.url);
    if let Some(uploaded) = video.item.uploaded {
        tag.set_year(date(uploaded));
    }
    match picture {
        Some(picture) if picture.starts_with(b"\xff\xd8\xff") => {
            tag.set_artwork(Img::jpeg(picture));
        }
        Some(picture) if picture.starts_with(b"\x89PNG") => tag.set_artwork(Img::png(picture)),
        _ => {}
    }
    tag.write_to_path(file)
}

/// `2026-12-26`. From Howard Hinnant's `civil_from_days`.
fn date(time: Timestamp) -> String {
    let days = time / (24 * 60 * 60) + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // Counted from March.
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = match month {
        0..10 => (year + era * 400, month + 3),
        _ => (year + era * 400 + 1, month - 9),
    };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_798_243_200), "2026-12-26");
        assert_eq!(date(1_798_761_599), "2026-12-31");
        assert_eq!(date(1_798_761_600), "2027-01-01");
    }
}
