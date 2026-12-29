use std::fmt;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use url::Url;
use wreq::cookie::Jar;
use wreq::header::{HeaderMap, HeaderValue};
use wreq::redirect::Policy;
use wreq::{Client, ClientBuilder, RequestBuilder};

use crate::chromium::chromium;
use crate::firefox::firefox;
use crate::hosts::Hosts;
use crate::masked::masked_url;
use crate::plugin::Memory;
use crate::trace;
use crate::types::{Header, Method, RequestError};

/// The longest page or picture.
pub const MAX_BODY: usize = 16 << 20;
const MAX_REDIRECTS: usize = 5;

/// How the text of a [`RequestError::Network`] starts if the device had no connection at all. Plugins
/// pass these errors on, so another variant would need a new version of their interface.
pub(crate) const OFFLINE: &str = "no internet connection";

/// A request from a plugin. Its address was already checked.
#[derive(Clone, Debug)]
pub struct Request {
    /// GET, POST, PUT or DELETE.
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

/// A cookie of someone's login. Whoever has it can use their account, so it must never be logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    /// What the site calls it.
    pub name: String,
    /// The secret.
    pub value: String,
    /// Without a dot at the start.
    pub domain: String,
    /// Whether only `domain` itself gets it, and not the hosts below it.
    pub host_only: bool,
    /// Where the addresses start that get it, usually `/`.
    pub path: String,
    /// In seconds since 1970, unless it has no end.
    pub expires: Option<i64>,
}

impl Cookie {
    /// Reads what Android's web view says about a cookie of this host. It looks like a `Set-Cookie` header,
    /// but it always has a domain. Only a dot before that means that the hosts below it get the cookie too.
    pub fn from_header(header: &str, host: &str) -> Option<Self> {
        let mut parts = header.split(';').map(str::trim);
        let (name, value) = parts.next()?.split_once('=')?;
        let mut cookie = Self {
            name: name.trim().into(),
            value: value.trim().into(),
            domain: host.into(),
            host_only: true,
            path: "/".into(),
            expires: None,
        };
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "domain" if !value.is_empty() => {
                    cookie.domain = value.trim_start_matches('.').to_ascii_lowercase();
                    cookie.host_only = !value.starts_with('.');
                }
                "path" if value.starts_with('/') => cookie.path = value.into(),
                "expires" => {
                    let time = jiff::fmt::rfc2822::parse(value).ok();
                    cookie.expires = time.map(|time| time.timestamp().as_second());
                }
                _ => {}
            }
        }
        (!cookie.name.is_empty()).then_some(cookie)
    }
}

impl fmt::Debug for Cookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cookie").field("name", &self.name).finish_non_exhaustive()
    }
}

/// A login that someone made on the site for this app. Whoever has it can use their account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Token {
    /// Without spaces.
    pub secret: String,
    /// The only server that gets it, such as `https://192.0.2.1:8443`.
    pub server: String,
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token")
    }
}

/// The cookies of one call: those that a site sets, and those of someone's login.
///
/// All clones share them. With a login, the core keeps them from call to call while the app runs, as a
/// browser does. Everything else starts without any: xHamster, for one, remembers the section that
/// someone visited last, and then redirects searches of everything to it.
#[derive(Clone, Default)]
pub struct Cookies {
    jar: Arc<Jar>,
    engine: Engine,
    token: Option<Arc<Token>>,
    /// What the plugin keeps between calls with this login.
    pub(crate) memory: Arc<Mutex<Memory>>,
}

/// The kind of browser to look like. Some sites only accept cookies from the kind that got them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    /// Chromium, and what is made from it.
    Chromium,
    /// Firefox, and what is made from it. Also without a login, because this one was compared with the
    /// real browser and has its newest version.
    #[default]
    Firefox,
}

impl Cookies {
    /// Starts with someone's login.
    pub fn of(login: &[Cookie], engine: Engine) -> Self {
        let cookies = Self { engine, ..Self::default() };
        // Anything else could add attributes.
        let fine = |text: &str| !text.contains(|c: char| c == ';' || c.is_ascii_control());
        for Cookie { name, value, domain, host_only, path, .. } in login {
            if ![name, value, domain, path].into_iter().all(|text| fine(text)) {
                log::warn!("left out a cookie with characters that it can't have");
                continue;
            }
            let mut cookie = format!("{name}={value}; Path={path}; Secure");
            if !host_only {
                cookie += &format!("; Domain={domain}");
            }
            cookies.jar.add(cookie.as_str(), format!("https://{domain}/"));
        }
        cookies
    }

    /// Whether they still have all of this login, so that they can go on with it. Otherwise the site
    /// deleted some of it, or someone logged in again.
    pub(crate) fn go_on_with(&self, login: &[Cookie], engine: Engine) -> bool {
        let has = |cookie: &Cookie| {
            self.jar.get_all().any(|now| is(&now, cookie) && now.value() == cookie.value)
        };
        self.engine == engine && login.iter().all(has)
    }

    /// The login of someone who has a token instead of cookies.
    pub(crate) fn of_token(token: Token) -> Self {
        Self { token: Some(Arc::new(token)), ..Self::default() }
    }

    /// The same for a [`Plugin`](crate::Plugin) without a [`Core`](crate::Core). Only `server`, such as
    /// `https://192.0.2.1:8443`, gets the token.
    pub fn with_token(server: impl Into<String>, secret: impl Into<String>) -> Self {
        Self::of_token(Token { secret: secret.into(), server: server.into() })
    }

    /// The `Authorization` header for an address, for a [`Fetch`] without a client that makes it.
    pub fn authorization(&self, url: &Url) -> Option<String> {
        let token = self.token.as_ref()?;
        let same = url.origin().ascii_serialization() == token.server;
        same.then(|| format!("Bearer {}", token.secret))
    }

    /// The kind of browser that they are from.
    pub fn engine(&self) -> Engine {
        self.engine
    }

    /// The `Cookie` header for an address, for a [`Fetch`] without a client that makes it.
    pub fn header(&self, url: &Url) -> String {
        let cookies = self.jar.matches(url.as_str());
        let cookies = cookies.map(|cookie| format!("{}={}", cookie.name(), cookie.value()));
        cookies.collect::<Vec<_>>().join("; ")
    }

    /// Takes a `Set-Cookie` header from an address, for the same.
    pub fn receive(&self, url: &Url, header: &str) {
        self.jar.add(header, url.as_str());
    }

    /// The values of the cookies with these names.
    pub(crate) fn values(&self, names: &[String]) -> Vec<(String, String)> {
        let cookies = self.jar.get_all().filter(|cookie| names.iter().any(|n| n == cookie.name()));
        cookies.map(|cookie| (cookie.name().to_owned(), cookie.value().to_owned())).collect()
    }

    /// What the site changed in the login that this started with, as pairs of the old and the new
    /// cookie. Others that it set are not part of the login, and neither is what it deleted.
    pub(crate) fn changes(&self, login: &[Cookie]) -> Vec<(Cookie, Cookie)> {
        let now: Vec<_> = self.jar.get_all().collect();
        let changed = |old: &Cookie| {
            let new = now.iter().find(|new| is(new, old))?;
            let expires = new.expires().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            let expires = expires.and_then(|time| time.as_secs().try_into().ok());
            let new = Cookie {
                value: new.value().into(),
                expires: expires.or(old.expires),
                ..old.clone()
            };
            (new != *old).then(|| (old.clone(), new))
        };
        login.iter().filter_map(changed).collect()
    }

    /// Sets a cookie for all of the address's host.
    pub(crate) fn set(&self, url: &Url, name: &str, value: &str) -> Result<(), RequestError> {
        // Anything else could add attributes, such as the domain.
        let fine = |text: &str| {
            text.bytes().all(|byte| byte.is_ascii_graphic() && !b"\",;\\=".contains(&byte))
        };
        if name.is_empty() || !fine(name) || !fine(value) {
            return Err(RequestError::NotAllowed("this cookie".into()));
        }
        self.jar.add(format!("{name}={value}; Path=/; Secure").as_str(), url.as_str());
        Ok(())
    }
}

/// Whether they are the same, apart from the value.
fn is(new: &wreq::cookie::Cookie, old: &Cookie) -> bool {
    new.name() == old.name
        && new.host().map(|host| host.to_string()).as_ref() == Some(&old.domain)
        && new.domain().is_none() == old.host_only
        && new.path() == Some(&old.path)
}

impl fmt::Debug for Cookies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cookies")
    }
}

/// The answer to a [`Request`].
#[derive(Debug, Default)]
pub struct Response {
    /// The status, also if it is an error.
    pub status: u16,
    /// All headers, `Location` included.
    pub headers: Vec<Header>,
    /// The body, decompressed.
    pub body: Body,
    /// For the log: how it came, without anything secret. Can be empty.
    pub about: String,
}

impl Response {
    /// The value of a header.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        let header = self.headers.iter().find(|header| header.name.eq_ignore_ascii_case(name))?;
        Some(&header.value)
    }
}

/// The body of a [`Response`], which may still be on its way.
pub struct Body(Pin<Box<dyn Stream<Item = Result<Bytes, RequestError>> + Send>>);

impl Body {
    /// The next piece, or `None` at the end.
    pub(crate) async fn next(&mut self) -> Option<Result<Bytes, RequestError>> {
        self.0.next().await
    }

    /// Waits for everything, but fails if it is longer than a limit.
    pub async fn read(mut self, max: usize) -> Result<Vec<u8>, RequestError> {
        let mut body = Vec::new();
        while let Some(piece) = self.next().await {
            let piece = piece?;
            if body.len() + piece.len() > max {
                return Err(RequestError::TooLarge);
            }
            body.extend_from_slice(&piece);
        }
        Ok(body)
    }
}

impl From<Vec<u8>> for Body {
    fn from(body: Vec<u8>) -> Self {
        Self(Box::pin(futures_util::stream::iter([Ok(body.into())])))
    }
}

impl Default for Body {
    fn default() -> Self {
        vec![].into()
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Body")
    }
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
pub struct Browser {
    chromium: Client,
    firefox: Client,
    /// What the scripts of a page send, by the same two.
    scripts: Arc<[HeaderMap; 2]>,
}

/// Whether a script of a page would send this, and not someone who opens a page.
fn is_from_script(request: &Request) -> bool {
    let has = |name: &str, start: &str| {
        let mut headers = request.headers.iter();
        headers.any(|h| h.name.eq_ignore_ascii_case(name) && h.value.starts_with(start))
    };
    request.method != Method::Get
        || has("x-requested-with", "")
        || has("accept", "application/json")
        || has("accept", "*/*")
}

/// Changes the headers for opening a page into those for a script. Recorded from Firefox 162 and
/// Chromium 159.
fn for_scripts(mut headers: HeaderMap) -> HeaderMap {
    for name in ["upgrade-insecure-requests", "sec-fetch-user"] {
        headers.remove(name);
    }
    // Only Chromium still has one then.
    if headers.remove("priority").is_some() && headers.contains_key("sec-ch-ua") {
        headers.insert("priority", HeaderValue::from_static("u=1, i"));
    }
    headers.insert("accept", HeaderValue::from_static("*/*"));
    headers.insert("sec-fetch-dest", HeaderValue::from_static("empty"));
    headers.insert("sec-fetch-mode", HeaderValue::from_static("cors"));
    headers
}

/// How the page that sends a request is related to its address. Without a page, it is the same site.
fn fetch_site(request: &Request) -> &'static str {
    let named = |name: &str| request.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name));
    let from = named("origin").or_else(|| named("referer"));
    let Some(from) = from.and_then(|header| Url::parse(&header.value).ok()) else {
        return "same-origin";
    };
    // Close enough, because the hosts of a plugin belong to one site.
    let domain = |url: &Url| {
        let host = url.host_str().unwrap_or_default();
        host.rsplit('.').take(2).map(str::to_owned).collect::<Vec<_>>()
    };
    if from.origin() == request.url.origin() {
        "same-origin"
    } else if domain(&from) == domain(&request.url) {
        "same-site"
    } else {
        "cross-site"
    }
}

/// Adds those of the plugin, and those of a script if it looks like one.
fn add_headers(
    mut builder: RequestBuilder,
    script: &HeaderMap,
    request: &Request,
) -> RequestBuilder {
    if is_from_script(request) {
        let mut headers = script.clone();
        headers.insert("sec-fetch-site", HeaderValue::from_static(fetch_site(request)));
        for header in &request.headers {
            headers.remove(&header.name);
        }
        builder = builder.default_headers(false).headers(headers);
    }
    for header in &request.headers {
        builder = builder.header(&header.name, &header.value);
    }
    builder
}

impl Browser {
    /// Fails if the TLS library does.
    pub fn new() -> Result<Self, wreq::Error> {
        let client = |builder: ClientBuilder| {
            builder
                .redirect(Policy::none())
                .https_only(true)
                .dns_resolver(trace::Lookup)
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(15))
                .build()
        };
        Ok(Self {
            chromium: client(Client::builder().emulation(chromium()))?,
            firefox: client(Client::builder().emulation(firefox()))?,
            scripts: Arc::new([chromium().headers, firefox().headers].map(for_scripts)),
        })
    }

    async fn send(&self, request: Request) -> Result<Response, RequestError> {
        let method = match request.method {
            Method::Get => wreq::Method::GET,
            Method::Post => wreq::Method::POST,
            Method::Put => wreq::Method::PUT,
            Method::Delete => wreq::Method::DELETE,
        };
        let [chromium, firefox] = &*self.scripts;
        let (client, script) = match request.cookies.engine {
            Engine::Chromium => (&self.chromium, chromium),
            Engine::Firefox => (&self.firefox, firefox),
        };
        let authorization = request.cookies.authorization(&request.url);
        let mut builder = client.request(method, request.url.as_str());
        if let Some(authorization) = authorization {
            builder = builder.header(wreq::header::AUTHORIZATION, authorization);
        }
        builder = add_headers(builder, script, &request);
        let sent = request.cookies.jar.matches(request.url.as_str());
        let sent: Vec<_> = sent.map(|cookie| cookie.name().to_owned()).collect();
        let engine = request.cookies.engine;
        builder = builder.cookie_provider(request.cookies.jar);
        if !request.body.is_empty() {
            builder = builder.body(request.body);
        }
        let start = Instant::now();
        let response = builder.send().await.map_err(network)?;
        let about = trace::describe(&response, engine, &sent, start.elapsed());

        let header = |(name, value): (&wreq::header::HeaderName, &wreq::header::HeaderValue)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            Header { name: name.as_str().into(), value }
        };
        let status = response.status().as_u16();
        let headers = response.headers().iter().map(header).collect();
        let pieces = response.bytes_stream().map(|piece| piece.map_err(network));
        Ok(Response { status, headers, body: Body(Box::pin(pieces)), about })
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

/// Whether the device has no way to reach other networks, such as in airplane mode. Doesn't notice if it
/// only has a connection that leads nowhere.
pub(crate) fn is_offline() -> bool {
    // This sends nothing. The system only looks for a route.
    let v4 = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| socket.connect((Ipv4Addr::new(1, 1, 1, 1), 443)));
    let v6 = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).and_then(|socket| {
        socket.connect((Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111), 443))
    });
    // Anything else, such as a sandbox that allows no sockets, says nothing about the connection.
    v4.is_err_and(|error| error.kind() == ErrorKind::NetworkUnreachable) && v6.is_err()
}

fn network(error: wreq::Error) -> RequestError {
    let is_timeout = error.is_timeout();
    // The error itself often only says that sending failed.
    // Without the address, because it can say what someone watches.
    let error = error.without_uri();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(error) = source {
        text = format!("{text}: {error}");
        source = error.source();
    }
    // The apps only show plain words, so this is the only place that has the details.
    log::debug!("a request failed: {text}");
    if is_offline() {
        RequestError::Network(format!("{OFFLINE}: {text}"))
    } else if is_timeout {
        RequestError::TimedOut
    } else {
        RequestError::Network(text)
    }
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
    let token = request.cookies.token.is_some();
    let is_ours =
        |name: &str| is_ours(name) || token && name.trim().eq_ignore_ascii_case("authorization");
    if let Some(header) = request.headers.iter().find(|header| is_ours(&header.name)) {
        return Err(RequestError::NotAllowed(format!("the header {}", header.name)));
    }
    let mut about = String::new();
    for _ in 0..=MAX_REDIRECTS {
        let mut response = fetch.fetch(request.clone()).await?;
        if !response.about.is_empty() {
            let set = response.headers.iter().filter(|h| h.name.eq_ignore_ascii_case("set-cookie"));
            let set: Vec<_> = set.filter_map(|h| h.value.split('=').next()).collect();
            about += &format!("{}, got {}", response.about, trace::names(&set));
        }
        let location = response.header("location");
        let (301 | 302 | 303 | 307 | 308, Some(location)) = (response.status, location) else {
            response.headers.retain(|h| !h.name.eq_ignore_ascii_case("set-cookie"));
            response.about = about;
            return Ok((request.url, response));
        };
        if !about.is_empty() {
            about += &format!(", {} to {}; ", response.status, masked_url(location));
        }
        let url = request.url.join(location);
        let url = url.map_err(|_| RequestError::NotAllowed(location.into()))?;
        request.url = hosts.check(url.as_str())?;
        if response.status < 307 {
            request.method = Method::Get;
            request.body.clear();
            request.headers.retain(|h| !h.name.eq_ignore_ascii_case("content-type"));
        }
    }
    Err(RequestError::Network("too many redirects".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, domain: &str, host_only: bool) -> Cookie {
        Cookie {
            name: name.into(),
            value: "old".into(),
            domain: domain.into(),
            host_only,
            path: "/".into(),
            expires: Some(4_000_000_000),
        }
    }

    /// The names of the cookies that an address gets.
    fn sent(cookies: &Cookies, url: &str) -> Vec<String> {
        let mut names: Vec<_> =
            cookies.jar.matches(url).map(|cookie| cookie.name().to_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn scripts_do_not_look_like_someone_who_opens_a_page() {
        let request = |method, headers: &[(&str, &str)]| Request {
            method,
            url: Url::parse("https://www.a.test/rate").unwrap(),
            headers: headers
                .iter()
                .map(|(name, value)| Header { name: (*name).into(), value: (*value).into() })
                .collect(),
            body: vec![],
            cookies: Cookies::default(),
        };
        assert!(!is_from_script(&request(Method::Get, &[("Referer", "https://www.a.test/")])));
        assert!(is_from_script(&request(Method::Get, &[("x-requested-with", "XMLHttpRequest")])));
        assert!(is_from_script(&request(Method::Get, &[("Accept", "*/*")])));
        assert!(is_from_script(&request(Method::Post, &[])));
        let site = |from| fetch_site(&request(Method::Post, &[("Origin", from)]));
        assert_eq!(site("https://www.a.test"), "same-origin");
        assert_eq!(site("https://api.a.test"), "same-site");
        assert_eq!(site("https://b.test"), "cross-site");

        for (page, priority) in [(chromium().headers, Some("u=1, i")), (firefox().headers, None)] {
            assert_eq!(page["sec-fetch-mode"], "navigate");
            let script = for_scripts(page.clone());
            assert_eq!(script["user-agent"], page["user-agent"]);
            assert_eq!(script["accept"], "*/*");
            assert_eq!(
                (&script["sec-fetch-dest"], &script["sec-fetch-mode"]),
                (&"empty".parse().unwrap(), &"cors".parse().unwrap())
            );
            assert!(!script.contains_key("sec-fetch-user"));
            assert!(!script.contains_key("upgrade-insecure-requests"));
            assert_eq!(script.get("priority").map(|value| value.to_str().unwrap()), priority);
        }
    }

    /// `unshare --user --net` runs it without a network.
    #[tokio::test]
    async fn a_failed_connection_says_whether_there_is_a_network() {
        let request = Request {
            method: Method::Get,
            // Nothing listens there.
            url: Url::parse("https://127.0.0.1:1").unwrap(),
            headers: vec![],
            body: vec![],
            cookies: Cookies::default(),
        };
        let error = Browser::new().unwrap().fetch(request).await.err();
        let Some(RequestError::Network(detail)) = error else { panic!("{error:?}") };
        assert_eq!(detail.starts_with(OFFLINE), is_offline(), "{detail}");
        assert!(detail.contains("onnect"), "{detail}");
    }

    /// As the real Firefox sends it with `XMLHttpRequest`.
    #[tokio::test]
    async fn sends_what_a_script_would() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let from = format!("http://{}", server.local_addr().unwrap());
        let url = Url::parse(&format!("{from}/rate")).unwrap();
        let client = Client::builder().emulation(firefox()).no_proxy().build().unwrap();
        let header = |name: &str, value: &str| Header { name: name.into(), value: value.into() };
        let request = Request {
            method: Method::Post,
            url: url.clone(),
            headers: vec![
                header("Accept", "application/json"),
                header("Content-Type", "application/json"),
                header("Origin", &from),
                header("Referer", &format!("{from}/")),
            ],
            body: b"{}".to_vec(),
            cookies: Cookies::default(),
        };
        let builder = client.request(wreq::Method::POST, url.as_str()).body("{}");
        let builder = add_headers(builder, &for_scripts(firefox().headers), &request);
        let read = async {
            let (mut connection, _) = server.accept().await.unwrap();
            let mut all = Vec::new();
            while !all.ends_with(b"{}") {
                assert!(connection.read_buf(&mut all).await.unwrap() > 0);
            }
            connection.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await.unwrap();
            String::from_utf8(all).unwrap()
        };
        let (sent, answer) = tokio::join!(read, builder.send());
        answer.unwrap();
        let mut names: Vec<_> =
            sent.lines().skip(1).filter_map(|line| line.split_once(": ")).collect();
        names.sort_unstable_by_key(|(name, _)| name.to_lowercase());
        let all: Vec<_> = names.iter().map(|(name, _)| name.to_lowercase()).collect();
        let expected = [
            "accept",
            "accept-encoding",
            "accept-language",
            "content-length",
            "content-type",
            "host",
            "origin",
            "referer",
            "sec-fetch-dest",
            "sec-fetch-mode",
            "sec-fetch-site",
            "te",
            "user-agent",
        ];
        assert_eq!(all, expected, "{sent}");
        let value =
            |name| names.iter().find(|(other, _)| other.eq_ignore_ascii_case(name)).unwrap().1;
        assert_eq!(value("accept"), "application/json");
        assert_eq!(value("sec-fetch-mode"), "cors");
        assert_eq!(value("sec-fetch-site"), "same-origin");
    }

    #[test]
    fn reads_cookies_from_headers() {
        let read = |header| Cookie::from_header(header, "www.a.test").unwrap();
        assert_eq!(
            read("il=a=b; domain=.A.test; path=/x; expires=Wed, 27 Jan 2027 10:00:00 GMT; secure"),
            Cookie {
                name: "il".into(),
                value: "a=b".into(),
                domain: "a.test".into(),
                host_only: false,
                path: "/x".into(),
                expires: Some(1_801_044_000),
            }
        );
        let here = read("a=b; domain=www.a.test; path=/");
        assert_eq!((here.domain.as_str(), here.host_only), ("www.a.test", true));
        let session = read("ss=1");
        assert_eq!((session.domain.as_str(), session.host_only), ("www.a.test", true));
        assert_eq!((session.path.as_str(), session.expires), ("/", None));
        assert!(Cookie::from_header("nothing", "a.test").is_none());
        assert!(Cookie::from_header("=1; path=/", "a.test").is_none());
    }

    /// This is the one that was compared with the newest version of the real browser first, and that
    /// PornHub didn't refuse.
    #[test]
    fn looks_like_firefox_without_a_login() {
        assert_eq!(Cookies::default().engine(), Engine::Firefox);
        assert_eq!(Cookies::with_token("https://a.test", "1").engine(), Engine::Firefox);
    }

    #[test]
    fn a_login_only_goes_where_a_browser_sends_it() {
        let login = [cookie("all", "example.com", false), cookie("exact", "www.example.com", true)];
        let cookies = Cookies::of(&login, Engine::Firefox);
        assert_eq!(sent(&cookies, "https://www.example.com/a"), ["all", "exact"]);
        assert_eq!(sent(&cookies, "https://a.www.example.com/"), ["all"]);
        assert!(sent(&cookies, "https://example.com.evil.test/").is_empty());
        assert!(sent(&cookies, "http://www.example.com/").is_empty());
        let evil = Cookie { value: "a; Domain=com".into(), ..login[0].clone() };
        assert!(
            sent(&Cookies::of(&[evil], Engine::Firefox), "https://www.example.com/").is_empty()
        );
    }

    #[test]
    fn a_token_only_goes_to_its_server() {
        let token = Token { secret: "s3cret".into(), server: "https://a.test:8443".into() };
        let cookies = Cookies::of_token(token.clone());
        let header = |url| cookies.authorization(&Url::parse(url).unwrap());
        assert_eq!(header("https://a.test:8443/b").unwrap(), "Bearer s3cret");
        for url in ["https://a.test/", "http://a.test:8443/", "https://b.a.test:8443/"] {
            assert_eq!(header(url), None, "{url}");
        }
        assert!(!format!("{token:?} {cookies:?}").contains("s3cret"));
    }

    #[test]
    fn notices_what_a_site_changes() {
        let login = [cookie("a", "example.com", false), cookie("b", "www.example.com", true)];
        let cookies = Cookies::of(&login, Engine::Firefox);
        assert!(cookies.changes(&login).is_empty());
        let url = "https://www.example.com/";
        cookies.jar.add(
            "a=new; Path=/; Domain=example.com; Secure; Expires=Fri, 01 Jan 2100 00:00:00 GMT",
            url,
        );
        cookies.jar.add("b=other; Path=/; Domain=example.com", url);
        cookies.jar.add("section=2; Path=/", url);
        let changes = cookies.changes(&login);
        let new = Cookie { value: "new".into(), expires: Some(4_102_444_800), ..login[0].clone() };
        assert!(changes == [(login[0].clone(), new)]);
    }

    #[test]
    fn goes_on_until_the_login_changes() {
        let login = [cookie("a", "example.com", false), cookie("b", "www.example.com", true)];
        let cookies = Cookies::of(&login, Engine::Firefox);
        let url = "https://www.example.com/";
        cookies.jar.add("section=2; Path=/", url);
        assert!(cookies.go_on_with(&login, Engine::Firefox));
        assert!(!cookies.go_on_with(&login, Engine::Chromium));
        let other = Cookie { value: "other".into(), ..login[0].clone() };
        assert!(!cookies.go_on_with(&[other], Engine::Firefox));
        cookies.jar.add("b=; Path=/; Max-Age=0", url);
        assert!(!cookies.go_on_with(&login, Engine::Firefox));
        assert!(!Cookies::default().go_on_with(&login, Engine::Firefox));
    }

    #[test]
    fn never_shows_the_secret() {
        let cookie = cookie("a", "example.com", true);
        let text =
            format!("{cookie:?} {:?}", Cookies::of(std::slice::from_ref(&cookie), Engine::Firefox));
        assert!(!text.contains("old"), "{text}");
    }
}
