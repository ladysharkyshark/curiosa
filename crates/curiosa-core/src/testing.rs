//! For the tests.

use crate::SiteNiche;
use crate::types::{Niche, VideoItem};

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

/// A niche whose name is its ID.
pub fn niche(site: &str, id: &str) -> SiteNiche {
    let item = Niche {
        id: id.into(),
        name: id.into(),
        description: None,
        picture: None,
        members: None,
        videos: None,
    };
    SiteNiche { site: site.into(), item }
}
