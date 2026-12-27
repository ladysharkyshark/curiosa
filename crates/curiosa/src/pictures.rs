//! Loads the pictures of videos, and keeps the ones that were visible last.

use std::collections::HashMap;
use std::io::Cursor;

use curiosa_core::types::RequestError;
use curiosa_core::{Answer, Seen};
use iced::Task;
use iced::widget::image::Handle;

use crate::preview::Preview;

/// Each needs up to 0.5 MB.
const KEEP: usize = 300;
/// Enough for the size of a card on a screen with scale 1.5.
const SIZE: (u32, u32) = (480, 270);

/// The pictures, by address.
#[derive(Default)]
pub struct Pictures {
    /// The card that the mouse is over.
    pub preview: Option<Preview>,
    /// The videos that count as watched, which get a check mark.
    pub seen: Seen,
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
        site: &str,
        url: String,
        get: impl FnOnce() -> Answer<'static, Vec<u8>, RequestError>,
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
        let bytes = get();
        let site = site.to_owned();
        Task::future(async move {
            let result = match bytes.await {
                Ok(bytes) => tokio::task::spawn_blocking(move || decode(&bytes))
                    .await
                    .unwrap_or_else(|_| Err("the decoder crashed".into())),
                // Without the address, because it says what someone watches.
                Err(RequestError::NotAllowed(_)) => Err("not on the plugin's hosts".into()),
                Err(error) => Err(format!("{error:?}")),
            };
            let handle = match result {
                Ok(handle) => {
                    log::info!("{site}: picture loaded");
                    Some(handle)
                }
                Err(error) => {
                    log::info!("{site}: picture failed: {error}");
                    None
                }
            };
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

fn decode(bytes: &[u8]) -> Result<Handle, String> {
    let start = || String::from_utf8_lossy(&bytes[..bytes.len().min(16)]).into_owned();
    let failed = |error| format!("{error}, {} bytes that start with {:?}", bytes.len(), start());
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let mut reader = reader.map_err(|error| error.to_string())?;
    reader.limits(limits());
    let picture = shrink(reader.decode().map_err(failed)?);
    Ok(Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()))
}

/// Sites choose the pictures, so a small file must not fill the memory.
pub fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    limits
}

/// Makes it as large as a card.
pub fn shrink(mut picture: image::DynamicImage) -> image::RgbaImage {
    if picture.width() > SIZE.0 && picture.height() > SIZE.1 {
        let filter = image::imageops::FilterType::Triangle;
        picture = picture.resize_to_fill(SIZE.0, SIZE.1, filter);
    }
    picture.into_rgba8()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_pictures_are_ignored() {
        assert!(decode(b"").is_err());
        assert!(decode(b"\x89PNG\r\n\x1a\nnothing").is_err());
    }
}
