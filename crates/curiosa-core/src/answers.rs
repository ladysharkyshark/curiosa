//! Keeps what sites answered for a while. The rows are in `library/answers.rs`.

use std::net::IpAddr;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::core::log_problem;
use crate::library::{Asked, Permit, Question};
use crate::types::{CommentPage, Creator, Niche, NichePage, VideoItem, VideoPage};
use crate::{Answer, Core, LibraryError, What};

/// An answer that can be kept.
pub(crate) trait Keep: Clone + Serialize + DeserializeOwned + Send + 'static {
    /// The part that is kept, or `None` for nothing. An empty page can be a mistake of the site or the
    /// plugin, and asking again is better than showing it for an hour. `server` is the one that someone
    /// entered in the plugin's settings.
    fn to_keep(&self, server: Option<&str>) -> Option<Self>;

    /// The videos in it, which can say that they were made with AI.
    fn videos(&self) -> &[VideoItem] {
        &[]
    }
}

impl Keep for VideoPage {
    fn to_keep(&self, server: Option<&str>) -> Option<Self> {
        let mut page = self.clone();
        // Someone's own server can have an address like that, which says nothing about them.
        let is_theirs = |url: &str| server.is_some_and(|server| url.starts_with(server));
        let has_ip = |url: &str| !is_theirs(url) && has_ip(url);
        for item in &mut page.items {
            item.preview.take_if(|url| has_ip(url));
            item.animation.take_if(|url| has_ip(url));
            item.thumbnail.take_if(|url| has_ip(url));
        }
        (!page.items.is_empty()).then_some(page)
    }

    fn videos(&self) -> &[VideoItem] {
        &self.items
    }
}

impl Keep for CommentPage {
    fn to_keep(&self, _: Option<&str>) -> Option<Self> {
        (!self.items.is_empty()).then(|| self.clone())
    }
}

impl Keep for Creator {
    fn to_keep(&self, _: Option<&str>) -> Option<Self> {
        Some(self.clone())
    }
}

impl Keep for NichePage {
    fn to_keep(&self, _: Option<&str>) -> Option<Self> {
        (!self.items.is_empty()).then(|| self.clone())
    }
}

impl Keep for Niche {
    fn to_keep(&self, _: Option<&str>) -> Option<Self> {
        Some(self.clone())
    }
}

/// The number of videos on a site.
impl Keep for u64 {
    fn to_keep(&self, _: Option<&str>) -> Option<Self> {
        Some(*self)
    }
}

/// Whether an address contains an IP address, which can be the user's. Such addresses are common for
/// streams, and previews are short streams.
fn has_ip(url: &str) -> bool {
    let url = url.replace("%3A", ":").replace("%3a", ":");
    url.split(|c: char| !c.is_ascii_hexdigit() && c != '.' && c != ':')
        .any(|part| part.trim_matches('.').parse::<IpAddr>().is_ok())
}

/// A question to a site whose answer may be kept.
pub(crate) struct Pending(Asked, Permit);

impl Core {
    /// Returns what the site answered before, if that is still good enough. Otherwise asks it, and
    /// keeps the answer. Only an answer is kept, and never an error.
    pub(crate) fn kept<T: Keep>(
        &self,
        site: &str,
        question: Question,
        cursor: Option<String>,
        ask: impl FnOnce() -> Answer<'static, T>,
    ) -> Answer<'static, T> {
        let Some(asked) = self.asked(site, question, cursor) else { return ask() };
        let site_id = asked.site.clone();
        if let Some(answer) = or_log(self.library().answer(&asked)).flatten() {
            log::debug!("{site}: answered from the library");
            return Box::pin(async { Ok(answer) });
        }
        let pending = self.pending(asked);
        let (core, answer) = (self.clone(), ask());
        Box::pin(async move {
            let answer = answer.await?;
            log_problem(core.library().found_ai(&site_id, answer.videos()).map(drop));
            core.keep(pending, &answer);
            Ok(answer)
        })
    }

    fn asked(&self, site: &str, question: Question, cursor: Option<String>) -> Option<Asked> {
        let plugin = self.site(site)?.build();
        Some(Asked { site: site.into(), plugin, question, cursor })
    }

    /// Call it before the site is asked, so that it notices if someone logs out in the meantime.
    fn pending(&self, asked: Asked) -> Option<Pending> {
        let permit = or_log(self.library().permit(&asked.question)).flatten()?;
        Some(Pending(asked, permit))
    }

    /// For the first page of a creator's videos that was not asked for with [`kept`](Self::kept).
    pub(crate) fn pending_check(&self, site: &str, creator: &str) -> Option<Pending> {
        self.pending(self.asked(site, Question::CreatorVideos(creator.into()), None)?)
    }

    /// Keeps an answer, if that is allowed.
    pub(crate) fn keep<T: Keep>(&self, pending: Option<Pending>, answer: &T) {
        let Some(Pending(asked, permit)) = pending else { return };
        let site = self.site(&asked.site);
        if let Some(answer) = answer.to_keep(site.as_ref().and_then(|site| site.server())) {
            log_problem(self.library().keep(&asked, &answer, permit));
        }
    }

    /// Forgets what the sites answered for a list, so that the next [`page`](Self::page) comes from the
    /// sites. Make a new [`Feed`](crate::Feed) after it.
    pub fn ask_again(&self, what: &What) {
        let library = self.library();
        log_problem(match what {
            What::Home(section) => library.ask_again(None, &Question::Home(*section)),
            What::Search(search) => library.ask_again(None, &Question::Search(search.clone())),
            What::Favourites => library.ask_again(None, &Question::Favourites),
            // These are never kept.
            What::Shorts => Ok(()),
            What::Niche { site, id, .. } => {
                library.ask_again(Some(site), &Question::Niche(id.clone()))
            }
            What::Creator { site, id, .. } => library
                .ask_again(Some(site), &Question::Creator(id.clone()))
                .and_then(|()| library.ask_again(Some(site), &Question::CreatorVideos(id.clone()))),
        });
    }
}

/// Without the library, the site can still be asked.
fn or_log<T>(result: Result<T, LibraryError>) -> Option<T> {
    result.inspect_err(|error| log::warn!("{error}")).ok()
}

#[cfg(test)]
mod tests;
