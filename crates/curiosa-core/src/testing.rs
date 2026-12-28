//! For the tests.

use crate::types::VideoItem;

/// A video of which only the ID is known.
pub fn item(id: &str) -> VideoItem {
    VideoItem {
        id: id.into(),
        title: format!("Video {id}"),
        thumbnail: None,
        preview: None,
        animation: None,
        duration: None,
        height: None,
        views: None,
        rating: None,
        uploaded: None,
        creator: None,
        watched: None,
        ai: false,
    }
}
