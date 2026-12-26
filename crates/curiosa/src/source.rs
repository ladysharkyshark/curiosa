use std::sync::Arc;

use curiosa_core::types::{Link, Query, RequestError, Video, VideoPage};
use curiosa_core::{CallError, Core};
use futures::FutureExt;
use futures::future::BoxFuture;

/// The answer to a question about a site. Dropping it cancels the question.
pub type Answer<T, E = CallError> = BoxFuture<'static, Result<T, E>>;

/// Where the app gets everything from. The tests have one of their own.
pub trait Source: Send + Sync + 'static {
    /// The IDs and names of the sites, in the order that they are shown.
    fn sites(&self) -> Vec<(String, String)>;
    /// Problems to show at the start.
    fn problems(&self) -> Vec<String> {
        vec![]
    }
    /// What a site shows first. The cursor is the `next` of the page before.
    fn home(&self, site: &str, cursor: Option<String>) -> Answer<VideoPage>;
    /// Searches a site.
    fn search(&self, site: &str, words: &str, cursor: Option<String>) -> Answer<VideoPage>;
    /// The videos of a creator, newest first.
    fn creator(&self, site: &str, id: &str, cursor: Option<String>) -> Answer<VideoPage>;
    /// Details and streams of a video, the best stream first.
    fn video(&self, site: &str, id: &str) -> Answer<Video>;
    /// Downloads a picture that the site named.
    fn image(&self, site: &str, url: &str) -> Answer<Vec<u8>, RequestError>;
    /// The site and ID of the video at an address, if a site knows it.
    fn find(&self, url: &str) -> BoxFuture<'static, Option<(String, String)>>;
}

/// Calls a method of a site's plugin.
macro_rules! call {
    ($core:expr, $site:expr, $error:expr, |$plugin:ident| $call:expr) => {
        match $core.site($site).cloned() {
            Some($plugin) => async move { $call.await }.boxed(),
            // Sites don't disappear while the app runs.
            None => async { Err($error) }.boxed(),
        }
    };
}

const UNKNOWN: CallError = CallError::Site(curiosa_core::types::Error::Unsupported);

impl Source for Core {
    fn sites(&self) -> Vec<(String, String)> {
        let name = |site: &Arc<curiosa_core::Plugin>| {
            let info = site.info();
            (info.id.clone(), info.name.clone())
        };
        self.sites().iter().map(name).collect()
    }

    fn problems(&self) -> Vec<String> {
        let failed = self.failed().iter();
        failed.map(|(file, error)| format!("{} doesn't work: {error}", file.display())).collect()
    }

    fn home(&self, site: &str, cursor: Option<String>) -> Answer<VideoPage> {
        call!(self, site, UNKNOWN, |plugin| plugin.home(cursor))
    }

    fn search(&self, site: &str, words: &str, cursor: Option<String>) -> Answer<VideoPage> {
        let query = Query {
            text: words.into(),
            sort: None,
            min_duration: None,
            max_duration: None,
            uploaded_after: None,
            filters: vec![],
        };
        call!(self, site, UNKNOWN, |plugin| plugin.search(query, cursor))
    }

    fn creator(&self, site: &str, id: &str, cursor: Option<String>) -> Answer<VideoPage> {
        let id = id.to_owned();
        call!(self, site, UNKNOWN, |plugin| plugin.creator_videos(id, cursor))
    }

    fn video(&self, site: &str, id: &str) -> Answer<Video> {
        let id = id.to_owned();
        call!(self, site, UNKNOWN, |plugin| plugin.video(id))
    }

    fn image(&self, site: &str, url: &str) -> Answer<Vec<u8>, RequestError> {
        let url = url.to_owned();
        call!(self, site, RequestError::Status(404), |plugin| plugin.image(&url))
    }

    fn find(&self, url: &str) -> BoxFuture<'static, Option<(String, String)>> {
        let (core, url) = (self.clone(), url.to_owned());
        async move {
            for site in core.sites() {
                if let Ok(Some(Link::Video(id))) = site.parse_url(&url).await {
                    return Some((site.info().id.clone(), id));
                }
            }
            None
        }
        .boxed()
    }
}
