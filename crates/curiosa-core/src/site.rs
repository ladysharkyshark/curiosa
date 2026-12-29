use std::pin::Pin;
use std::sync::Arc;

use crate::plugin::site_address;
use crate::plugin_settings::SettingValues;
use crate::types::{
    Account, CommentPage, Creator, CreatorItem, CreatorPage, Error, Features, FollowTarget, Header,
    HomeSection, Info, Link, Media, Niche, NichePage, Query, RequestError, ShortPage, ShortsSource,
    Video, VideoItem, VideoPage,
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

/// A niche, and the site that it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteNiche {
    /// The ID of the site.
    pub site: String,
    /// Which one.
    pub item: Niche,
}

/// What a site can do. Every [`Plugin`] is one, and the tests of the apps have their own.
///
/// Whatever is not implemented fails with [`Error::Unsupported`].
pub trait Site: Send + Sync {
    /// What the site is called, and what it can do.
    fn info(&self) -> &Info;

    /// Another number for every change of the plugin or its settings, because what the one before returned can be wrong.
    fn build(&self) -> u64 {
        self.info().version.into()
    }

    /// The same site with other values for its settings. `None` if it has none.
    fn with_settings(&self, values: &SettingValues) -> Option<Arc<dyn Site>> {
        let _ = values;
        None
    }

    /// The server that someone entered in the settings, such as `https://192.0.2.1:8443`.
    fn server(&self) -> Option<&str> {
        None
    }

    /// Recognises an address that someone pasted.
    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        let _ = url;
        Box::pin(async { Ok(None) })
    }

    /// Lists for someone who isn't looking for anything yet. `cursor` is the `next` of the page before.
    fn home(&self, section: HomeSection, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported((section, cursor))
    }

    /// Searches the whole site.
    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported((query, cursor))
    }

    /// Details and streams of a video, the stream to try first at the front.
    fn video(&self, id: String) -> Answer<'_, Video> {
        unsupported(id)
    }

    /// Forgets the intro of a video if it isn't really there. Only needed for streams that came with a
    /// list, because [`video`](Self::video) does it too.
    fn check_intro<'a>(
        &'a self,
        id: &'a str,
        media: &'a mut Media,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        let _ = id;
        media.intro = None;
        Box::pin(async {})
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

    /// The videos that someone watched on the site, the last one first.
    fn watch_history(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported(cursor)
    }

    /// The videos that the site says were made with AI, the newest first.
    fn ai_videos(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        unsupported(cursor)
    }

    /// About how many videos the site has.
    fn library_size(&self) -> Answer<'_, u64> {
        unsupported(())
    }

    /// Short videos to swipe through. If one has no streams, [`video`](Self::video) has them.
    fn shorts(&self, source: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        unsupported((source, cursor))
    }

    /// Niches that fit the words, or all of them.
    fn niches(&self, words: Option<String>, cursor: Option<String>) -> Answer<'_, NichePage> {
        unsupported((words, cursor))
    }

    /// Details of a niche.
    fn niche(&self, id: String) -> Answer<'_, Niche> {
        unsupported(id)
    }

    /// The niches that someone follows on the site.
    fn followed_niches(&self, cursor: Option<String>) -> Answer<'_, NichePage> {
        unsupported(cursor)
    }

    /// Tells the site how far someone watched a video, in seconds.
    fn report_watched(
        &self,
        video: String,
        position: u32,
        duration: Option<u32>,
    ) -> Answer<'_, ()> {
        unsupported((video, position, duration))
    }

    /// Tells the site that someone watches a video, so that it counts as a view. The ticket is the
    /// `view_ticket` of the [`Video`], if there still is one.
    fn report_view(&self, video: String, ticket: Option<String>) -> Answer<'_, ()> {
        unsupported((video, ticket))
    }

    /// Likes a video on the site, or takes that back.
    fn set_liked(&self, video: String, liked: bool) -> Answer<'_, ()> {
        unsupported((video, liked))
    }

    /// Follows a creator or niche on the site, or stops that.
    fn set_subscribed(&self, target: FollowTarget, subscribed: bool) -> Answer<'_, ()> {
        unsupported((target, subscribed))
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

impl dyn Site {
    /// Where the site is: the server from the settings, or else the first of its hosts. Without a
    /// slash at the end.
    pub fn address(&self) -> Option<String> {
        site_address(self.info(), self.server())
    }
}

impl Site for Plugin {
    fn info(&self) -> &Info {
        self.info()
    }

    fn build(&self) -> u64 {
        self.build()
    }

    fn with_settings(&self, values: &SettingValues) -> Option<Arc<dyn Site>> {
        let has = !self.info().settings.is_empty();
        has.then(|| Arc::new(self.with_settings(values)) as _)
    }

    fn server(&self) -> Option<&str> {
        self.server()
    }

    fn parse_url<'a>(&'a self, url: &'a str) -> Answer<'a, Option<Link>> {
        Box::pin(self.parse_url(url))
    }

    fn home(&self, section: HomeSection, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.home(section, cursor))
    }

    fn search(&self, query: Query, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.search(query, cursor))
    }

    fn video(&self, id: String) -> Answer<'_, Video> {
        Box::pin(self.video(id))
    }

    fn check_intro<'a>(
        &'a self,
        id: &'a str,
        media: &'a mut Media,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(self.check_intro(id, media))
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

    fn watch_history(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.watch_history(cursor))
    }

    fn ai_videos(&self, cursor: Option<String>) -> Answer<'_, VideoPage> {
        Box::pin(self.ai_videos(cursor))
    }

    fn library_size(&self) -> Answer<'_, u64> {
        Box::pin(self.library_size())
    }

    fn shorts(&self, source: ShortsSource, cursor: Option<String>) -> Answer<'_, ShortPage> {
        Box::pin(self.shorts(source, cursor))
    }

    fn niches(&self, words: Option<String>, cursor: Option<String>) -> Answer<'_, NichePage> {
        Box::pin(self.niches(words, cursor))
    }

    fn niche(&self, id: String) -> Answer<'_, Niche> {
        Box::pin(self.niche(id))
    }

    fn followed_niches(&self, cursor: Option<String>) -> Answer<'_, NichePage> {
        Box::pin(self.followed_niches(cursor))
    }

    fn report_watched(
        &self,
        video: String,
        position: u32,
        duration: Option<u32>,
    ) -> Answer<'_, ()> {
        Box::pin(self.report_watched(video, position, duration))
    }

    fn report_view(&self, video: String, ticket: Option<String>) -> Answer<'_, ()> {
        Box::pin(self.report_view(video, ticket))
    }

    fn set_liked(&self, video: String, liked: bool) -> Answer<'_, ()> {
        Box::pin(self.set_liked(video, liked))
    }

    fn set_subscribed(&self, target: FollowTarget, subscribed: bool) -> Answer<'_, ()> {
        Box::pin(self.set_subscribed(target, subscribed))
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
