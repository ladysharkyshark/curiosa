use std::pin::Pin;

use crate::types::{
    CommentPage, Creator, CreatorItem, Error, Header, Info, Link, Query, RequestError, Video,
    VideoItem, VideoPage,
};
use crate::{CallError, Plugin, Response};

/// The answer to a call. Dropping it cancels the call.
pub type Answer<'a, T, E = CallError> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// A video, and where it is from.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteVideo {
    /// The ID of the site.
    pub site: String,
    /// What the site says about it. Without `views`, `rating` and `preview` if it is from the library.
    pub item: VideoItem,
}

/// A creator, and the site that they are on.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteCreator {
    /// The ID of the site.
    pub site: String,
    /// Who.
    pub item: CreatorItem,
}

/// What a site can do. Every [`Plugin`] is one, and the tests of the apps have their own.
///
/// Whatever is not implemented fails with [`Error::Unsupported`].
pub trait Site: Send + Sync {
    /// What the site is called, and what it can do.
    fn info(&self) -> &Info;

    /// Recognises an address that someone pasted.
    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        let _ = url;
        Box::pin(async { Ok(None) })
    }

    /// What the site shows first. `cursor` is the `next` of the page before.
    fn home(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported(cursor)
    }

    /// Searches the whole site.
    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported((query, cursor))
    }

    /// Details and streams of a video, the stream to try first at the front.
    fn video(&self, id: String) -> Answer<'_, Video> {
        unsupported(id)
    }

    /// Details of a creator.
    fn creator(&self, id: String) -> Answer<'_, Creator> {
        unsupported(id)
    }

    /// A creator's videos, newest first.
    fn creator_videos(&self, id: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported((id, cursor))
    }

    /// Comments on a video.
    fn comments(&self, video: String, cursor: Option<String>) -> Answer<'_, CommentPage> {
        unsupported((video, cursor))
    }

    /// Downloads a thumbnail or avatar.
    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        Box::pin(async move { Err(RequestError::NotAllowed(url.into())) })
    }

    /// Opens a part of a video, for downloads. Returns its address after redirects too, and also
    /// succeeds if the status is an error.
    fn open<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [Header],
    ) -> Answer<'a, (String, Response), RequestError> {
        let _ = headers;
        Box::pin(async move { Err(RequestError::NotAllowed(url.into())) })
    }
}

/// The parameters are only there to be used.
fn unsupported<'a, T: 'a>(_: impl Sized) -> Answer<'a, T> {
    Box::pin(async { Err(Error::Unsupported.into()) })
}

impl Site for Plugin {
    fn info(&self) -> &Info {
        self.info()
    }

    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        Box::pin(self.parse_url(url))
    }

    fn home(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.home(cursor))
    }

    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.search(query, cursor))
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(self.video(id))
    }

    fn creator(&self, id: String) -> Answer<'_, Creator> {
        Box::pin(self.creator(id))
    }

    fn creator_videos(&self, id: String, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.creator_videos(id, cursor))
    }

    fn comments(&self, video: String, cursor: Option<String>) -> Answer<'_, CommentPage> {
        Box::pin(self.comments(video, cursor))
    }

    fn image<'a>(&'a self, url: &'a str) -> Answer<'a, Vec<u8>, RequestError> {
        Box::pin(self.image(url))
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [Header],
    ) -> Answer<'a, (String, Response), RequestError> {
        Box::pin(self.open(url, headers))
    }
}
