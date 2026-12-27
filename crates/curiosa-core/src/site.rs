use std::pin::Pin;
use std::sync::Arc;

use crate::types::{
    Account, CommentPage, Creator, CreatorItem, CreatorPage, Error, Features, Header, Info, Link,
    Query, RequestError, Video, VideoItem, VideoPage,
};
use crate::{CallError, Cookies, Plugin, Response};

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

    /// Another number for every change of the plugin, because what the one before returned can be wrong.
    fn build(&self) -> u64 {
        self.info().version.into()
    }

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

    /// The same site, for one call with someone's login. `None` if it has no accounts.
    fn logged_in(&self, login: Cookies) -> Option<Arc<dyn Site>> {
        let _ = login;
        None
    }

    /// Who is logged in. Fails with [`Error::LoginRequired`] if the site does not accept the login.
    fn account(&self) -> Answer<'_, Account> {
        unsupported(())
    }

    /// The videos that someone saved on the site, the last one first.
    fn favourites(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported(cursor)
    }

    /// The creators that someone follows on the site.
    fn subscriptions(&self, cursor: Option<String>) -> Answer<'_, CreatorPage> {
        unsupported(cursor)
    }

    /// The videos of all those creators together, the newest first.
    fn new_videos(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported(cursor)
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

    fn build(&self) -> u64 {
        self.build()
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

    fn logged_in(&self, login: Cookies) -> Option<Arc<dyn Site>> {
        let has = self.info().features.contains(Features::ACCOUNT);
        has.then(|| Arc::new(self.logged_in(login)) as _)
    }

    fn account(&self) -> Answer<'_, Account> {
        Box::pin(self.account())
    }

    fn favourites(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.favourites(cursor))
    }

    fn subscriptions(&self, cursor: Option<String>) -> Answer<'_, CreatorPage> {
        Box::pin(self.subscriptions(cursor))
    }

    fn new_videos(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.new_videos(cursor))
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
