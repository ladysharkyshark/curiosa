use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use url::Url;
use wreq::Client;
use wreq::cookie::Jar;
use wreq::redirect::Policy;
use wreq_util::Emulation;

use crate::hosts::Hosts;
use crate::types::{Header, Method, RequestError};

const MAX_BODY: usize = 16 << 20;
const MAX_REDIRECTS: usize = 5;

/// A request from a plugin. Its address was already checked.
#[derive(Clone, Debug)]
pub struct Request {
    /// GET or POST.
    pub method: Method,
    /// Always HTTPS.
    pub url: Url,
    /// Without the ones that the client sets itself.
    pub headers: Vec<Header>,
    /// Empty for GET.
    pub body: Vec<u8>,
    /// The cookies of the call that this request is for.
    pub cookies: Cookies,
}

/// The cookies that a site sets during one call.
///
/// Every call starts without any. xHamster, for one, remembers the section that someone visited last,
/// and then redirects searches of everything to it.
#[derive(Clone, Default)]
pub struct Cookies(Arc<Jar>);

impl Cookies {
    /// Sets a cookie for all of the address's host.
    pub(crate) fn set(&self, url: &Url, name: &str, value: &str) -> Result<(), RequestError> {
        // Anything else could add attributes, such as the domain.
        let fine = |text: &str| {
            text.bytes().all(|byte| byte.is_ascii_graphic() && !b"\",;\\=".contains(&byte))
        };
        if name.is_empty() || !fine(name) || !fine(value) {
            return Err(RequestError::NotAllowed("this cookie".into()));
        }
        self.0.add(format!("{name}={value}; Path=/; Secure").as_str(), url.as_str());
        Ok(())
    }
}

impl fmt::Debug for Cookies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cookies")
    }
}

/// The answer to a [`Request`].
#[derive(Clone, Debug, Default)]
pub struct Response {
    /// The status, also if it is an error.
    pub status: u16,
    /// All headers, `Location` included.
    pub headers: Vec<Header>,
    /// The body, decompressed.
    pub body: Vec<u8>,
}

/// Sends requests. Tests have their own, which answers with saved pages.
pub trait Fetch: Send + Sync {
    /// Sends one request. Must not follow redirects, because their addresses have to be checked.
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>>;
}

/// An HTTP client that looks like a browser. All plugins can share one.
#[derive(Clone)]
pub struct Browser(Client);

impl Browser {
    /// Fails if the TLS library does.
    pub fn new() -> Result<Self, wreq::Error> {
        let client = Client::builder()
            .emulation(Emulation::Chrome149)
            .redirect(Policy::none())
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(15))
            .build()?;
        Ok(Self(client))
    }

    async fn send(&self, request: Request) -> Result<Response, RequestError> {
        let method = match request.method {
            Method::Get => wreq::Method::GET,
            Method::Post => wreq::Method::POST,
        };
        let mut builder = self.0.request(method, request.url.as_str());
        builder = builder.cookie_provider(request.cookies.0);
        for header in &request.headers {
            builder = builder.header(&header.name, &header.value);
        }
        if !request.body.is_empty() {
            builder = builder.body(request.body);
        }
        let response = builder.send().await.map_err(network)?;

        let header = |(name, value): (&wreq::header::HeaderName, &wreq::header::HeaderValue)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            Header { name: name.as_str().into(), value }
        };
        let status = response.status().as_u16();
        let headers = response.headers().iter().map(header).collect();
        let mut body = Vec::new();
        let mut chunks = std::pin::pin!(response.bytes_stream());
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(network)?;
            if body.len() + chunk.len() > MAX_BODY {
                return Err(RequestError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Response { status, headers, body })
    }
}

impl Fetch for Browser {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(self.send(request))
    }
}

fn network(error: wreq::Error) -> RequestError {
    if error.is_timeout() {
        return RequestError::TimedOut;
    }
    // The error itself often only says that sending failed.
    // Without the address, because it can say what someone watches.
    let error = error.without_uri();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(error) = source {
        text = format!("{text}: {error}");
        source = error.source();
    }
    RequestError::Network(text)
}

/// Whether the client sets this header itself, or it would get around a limit.
pub fn is_ours(name: &str) -> bool {
    let ours = [
        "accept-encoding",
        "connection",
        "content-length",
        "cookie",
        "host",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "user-agent",
    ];
    ours.iter().any(|header| name.trim().eq_ignore_ascii_case(header))
}

/// Sends a request for a plugin, and follows redirects as long as they stay on its hosts. Returns the
/// last address too.
pub async fn send(
    fetch: &dyn Fetch,
    hosts: &Hosts,
    mut request: Request,
) -> Result<(Url, Response), RequestError> {
    if let Some(header) = request.headers.iter().find(|header| is_ours(&header.name)) {
        return Err(RequestError::NotAllowed(format!("the header {}", header.name)));
    }
    for _ in 0..=MAX_REDIRECTS {
        let mut response = fetch.fetch(request.clone()).await?;
        let location = response.headers.iter().find(|h| h.name.eq_ignore_ascii_case("location"));
        let (301 | 302 | 303 | 307 | 308, Some(location)) = (response.status, location) else {
            response.headers.retain(|h| !h.name.eq_ignore_ascii_case("set-cookie"));
            return Ok((request.url, response));
        };
        let url = request.url.join(&location.value);
        let url = url.map_err(|_| RequestError::NotAllowed(location.value.clone()))?;
        request.url = hosts.check(url.as_str())?;
        if response.status < 307 {
            request.method = Method::Get;
            request.body.clear();
            request.headers.retain(|h| !h.name.eq_ignore_ascii_case("content-type"));
        }
    }
    Err(RequestError::Network("too many redirects".into()))
}
