//! Loads the pictures of videos, and keeps the ones that were visible last.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use iced::Task;
use iced::widget::image::Handle;

use crate::source::Source;

/// Each needs up to 0.5 MB.
const KEEP: usize = 300;
/// Enough for the size of a card on a screen with scale 1.5.
const SIZE: (u32, u32) = (480, 270);

/// The pictures, by address.
#[derive(Default)]
pub struct Pictures {
    pictures: HashMap<String, Picture>,
    clock: u64,
}

struct Picture {
    /// `None` while it loads, and if it cannot be loaded.
    handle: Option<Handle>,
    used: u64,
}

impl Pictures {
    /// The picture, if it is there already.
    pub fn get(&self, url: &str) -> Option<&Handle> {
        self.pictures.get(url)?.handle.as_ref()
    }

    /// Loads a picture that becomes visible, if that has not been tried yet.
    pub fn load(
        &mut self,
        source: &Arc<dyn Source>,
        site: &str,
        url: String,
    ) -> Task<(String, Option<Handle>)> {
        self.clock += 1;
        if let Some(picture) = self.pictures.get_mut(&url) {
            picture.used = self.clock;
            return Task::none();
        }
        if self.pictures.len() >= KEEP {
            let mut used: Vec<_> = self.pictures.values().map(|picture| picture.used).collect();
            // Several at once, so that this is not done for each new one.
            let (_, &mut limit, _) = used.select_nth_unstable(KEEP / 10);
            self.pictures.retain(|_, picture| picture.used > limit);
        }
        self.pictures.insert(url.clone(), Picture { handle: None, used: self.clock });
        let bytes = source.image(site, &url);
        let site = site.to_owned();
        Task::future(async move {
            let handle = match bytes.await {
                Ok(bytes) => {
                    tokio::task::spawn_blocking(move || decode(&bytes)).await.ok().flatten()
                }
                Err(_) => None,
            };
            let result = if handle.is_some() { "loaded" } else { "failed" };
            log::info!("{site}: picture {result}");
            (url, handle)
        })
    }

    /// Takes the result of [`Self::load`].
    pub fn loaded(&mut self, url: &str, handle: Option<Handle>) {
        if let Some(picture) = self.pictures.get_mut(url) {
            picture.handle = handle;
        }
    }
}

fn decode(bytes: &[u8]) -> Option<Handle> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    // Sites choose the pictures, so a small file must not fill the memory.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width() > SIZE.0 && picture.height() > SIZE.1 {
        let filter = image::imageops::FilterType::Triangle;
        picture = picture.resize_to_fill(SIZE.0, SIZE.1, filter);
    }
    let picture = picture.into_rgba8();
    Some(Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_pictures_are_ignored() {
        assert!(decode(b"").is_none());
        assert!(decode(b"\x89PNG\r\n\x1a\nnothing").is_none());
    }
}
