use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use url::Url;
use wasmtime::component::{Accessor, Component, HasData, Linker};
use wasmtime::{Config, Engine, ResourceLimiter, Store, UpdateDeadline};

use crate::adaptive;
use crate::hosts::Hosts;
use crate::http::{self, Cookies, Fetch, Response};
use crate::intro::{Intros, MAX_WAIT, MAX_WAIT_AHEAD};
use crate::plugin_log::{self, Call};
use crate::plugin_settings::{self, SettingValues};
use crate::stream;
use crate::types::{
    Account, CommentPage, Creator, CreatorItem, CreatorPage, Error, Features, FollowTarget, Header,
    HomeSection, Info, Link, Media, Method, Niche, NichePage, Query, RequestError, ShortPage,
    ShortsSource, Video, VideoItem, VideoPage,
};

#[allow(missing_docs, unsafe_code, clippy::undocumented_unsafe_blocks)]
pub mod bindings {
    wasmtime::component::bindgen!({
        path: "../curiosa-plugin/wit",
        world: "plugin",
        // So that all of them can be interrupted.
        exports: { default: async },
        additional_derives: [PartialEq, serde::Deserialize, serde::Serialize],
    });
}
use bindings::curiosa::plugin as wit;

/// Every type needs these if one has them, but wasmtime can't derive them for flags. Only what a plugin
/// says about itself has flags, and that is never kept.
mod flags {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser};

    use crate::types::Features;

    impl Serialize for Features {
        fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(ser::Error::custom("features are not kept"))
        }
    }

    impl<'de> Deserialize<'de> for Features {
        fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
            Err(de::Error::custom("features are not kept"))
        }
    }
}

impl HomeSection {
    /// What a site has to have for it.
    pub fn feature(self) -> Features {
        match self {
            Self::Recommended => Features::RECOMMENDED,
            Self::Popular => Features::POPULAR,
            Self::Newest => Features::NEWEST,
        }
    }
}

/// How often we look whether a plugin computes for too long.
const TICK: Duration = Duration::from_millis(10);
/// 5 seconds, only counting the plugin's own work.
const MAX_TICKS: u32 = 500;
/// With all of its requests.
const MAX_CALL: Duration = Duration::from_secs(30);
const MAX_REQUESTS: u32 = 50;
/// In bytes, of all memories of a call together.
const MAX_MEMORY: usize = 128 << 20;
/// In elements, of all tables of a call together.
const MAX_TABLES: usize = 100_000;

/// Why a plugin could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// It is not a plugin, or for another version of the app.
    #[error("not a plugin for this version of the app: {0}")]
    Incompatible(String),
    /// The file could not be read.
    #[error("could not read the file: {0}")]
    File(std::io::Error),
    /// It crashed or got stuck when asked what it is.
    #[error(transparent)]
    Info(#[from] CallError),
    /// Not `www.example.com` or `*.example.com`.
    #[error("the plugin wants access to {0:?}, which is not a host")]
    Host(String),
    /// It describes settings that can't work.
    #[error("the plugin's settings have a mistake: {0}")]
    Settings(String),
}

/// Why a plugin gave no result.
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    /// The plugin's own answer.
    #[error("{0}")]
    Site(#[from] Error),
    /// A bug in the plugin.
    #[error("the plugin crashed: {0}")]
    Crashed(String),
    /// It kept computing.
    #[error("the plugin took too much computing time")]
    TooMuchWork,
    /// It wanted more than it may have.
    #[error("the plugin ran out of memory")]
    TooMuchMemory,
    /// Most likely, the site did not answer in time.
    #[error("the plugin took too long")]
    TimedOut,
    /// There is no plugin for this site, or it is turned off.
    #[error("there is no plugin for this site")]
    NoPlugin,
    /// The plugin needs the address of a server, and nobody entered one in its settings.
    #[error("the address of the server is missing in the settings")]
    NoServer,
    /// This needs an account, and nobody is logged in, or the library is incognito.
    #[error("not logged in to this site")]
    LoggedOut,
    /// The site does not accept the login any more.
    #[error("the login for this site does not work any more")]
    LoginExpired,
}

impl From<wasmtime::Error> for CallError {
    fn from(error: wasmtime::Error) -> Self {
        match error.downcast_ref::<Limit>() {
            Some(Limit::Work) => Self::TooMuchWork,
            Some(Limit::Memory) => Self::TooMuchMemory,
            None => Self::Crashed(error.root_cause().to_string()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Limit {
    #[error("too much work")]
    Work,
    #[error("too much memory")]
    Memory,
}

/// Loads plugins. One is enough for all of them.
pub struct Runtime {
    engine: Engine,
    linker: Linker<State>,
    clock: Arc<Clock>,
}

impl Runtime {
    /// Fails if this processor is not supported.
    pub fn new() -> wasmtime::Result<Self> {
        Self::with_config(Config::new())
    }

    /// The same with other settings of wasmtime.
    pub fn with_config(mut config: Config) -> wasmtime::Result<Self> {
        config.epoch_interruption(true);
        let engine = Engine::new(&config)?;
        let mut linker = Linker::new(&engine);
        bindings::Plugin::add_to_linker::<_, State>(&mut linker, |state| state)?;
        let clock = Clock::start(engine.clone())?;
        Ok(Self { engine, linker, clock })
    }

    /// Loads a plugin, which sends its requests with `fetch`.
    pub async fn load(&self, wasm: Vec<u8>, fetch: Arc<dyn Fetch>) -> Result<Plugin, LoadError> {
        let incompatible = |error: wasmtime::Error| LoadError::Incompatible(format!("{error:#}"));
        let mut build = DefaultHasher::new();
        wasm.hash(&mut build);
        // Compiling takes a moment.
        let engine = self.engine.clone();
        let component = tokio::task::spawn_blocking(move || Component::new(&engine, wasm));
        let component = component.await.unwrap_or_else(|error| Err(wasmtime::Error::new(error)));
        let component = component.map_err(incompatible)?;
        let component = self.linker.instantiate_pre(&component).map_err(incompatible)?;
        let component = bindings::PluginPre::new(component).map_err(incompatible)?;
        let clock = self.clock.clone();
        let mut code = Code {
            component,
            fetch,
            clock,
            login_values: vec![],
            target: plugin_log::target("new"),
            intros: Intros::default(),
        };

        // Without any hosts, it has no network yet.
        let info = code.info().await?;
        plugin_settings::check_info(&info).map_err(LoadError::Settings)?;
        let hosts = Hosts::new(&info.site_hosts).map_err(LoadError::Host)?;
        code.login_values = info.login_values.clone();
        code.target = plugin_log::target(&info.id);
        let media = info.media_hosts.iter().chain(&info.site_hosts);
        let media = Hosts::new(media).map_err(LoadError::Host)?;
        let settings = plugin_settings::values(&info.settings, &SettingValues::new());
        Ok(Plugin {
            code: Arc::new(code),
            hosts: Arc::new(hosts),
            media: Arc::new(media),
            info: Arc::new(info),
            build: build.finish(),
            settings: Arc::new(settings),
            login: None,
            memory: Arc::default(),
        })
    }
}

/// A site.
///
/// Every call runs in an instance of its own, so a crash does not affect other calls. To cancel a
/// call, drop its future. Calls need a Tokio runtime. Cheap to clone.
#[derive(Clone)]
pub struct Plugin {
    code: Arc<Code>,
    /// Where the plugin itself may connect.
    hosts: Arc<Hosts>,
    /// Where pictures and streams may come from.
    media: Arc<Hosts>,
    info: Arc<Info>,
    build: u64,
    /// A value for every setting, except for a server that nobody entered.
    settings: Arc<SettingValues>,
    /// Goes to `site_hosts` with every request, and with those for pictures and streams if the plugin
    /// has `MEDIA_LOGIN`.
    login: Option<Cookies>,
    memory: Arc<Mutex<Memory>>,
}

/// What it takes to run a plugin.
struct Code {
    component: bindings::PluginPre<State>,
    fetch: Arc<dyn Fetch>,
    clock: Arc<Clock>,
    /// The names of the login's cookies that the plugin may see.
    login_values: Vec<String>,
    /// For the log.
    target: Arc<str>,
    intros: Intros,
}

/// Runs one of the plugin's async functions, in a new instance.
macro_rules! call {
    ($plugin:expr, $function:ident $(, $argument:expr)*) => {{
        if $plugin.needs_server() {
            return Err(CallError::NoServer);
        }
        let code = &$plugin.code;
        let log = Call::new(code.target.clone());
        let timed = log.start(
            stringify!($function).trim_start_matches("call_"),
            $plugin.login.is_some(),
        );
        let call = async {
            let _running = code.clock.run();
            let mut store = $plugin.store($plugin.login.clone(), log);
            let instance = code.component.instantiate_async(&mut store).await?;
            let site = instance.curiosa_plugin_site();
            let call = async |accessor: &Accessor<State>| {
                site.$function(accessor, $($argument),*).await
            };
            store.run_concurrent(call).await?
        };
        let result: Result<wasmtime::Result<Result<_, Error>>, _> =
            tokio::time::timeout(MAX_CALL, call).await;
        let result = match result {
            Err(_) => Err(CallError::TimedOut),
            Ok(Err(error)) => Err(error.into()),
            Ok(Ok(result)) => result.map_err(CallError::Site),
        };
        timed.end(plugin_log::call_result(&result));
        result
    }};
}

impl Code {
    fn store(
        &self,
        hosts: Arc<Hosts>,
        settings: Arc<SettingValues>,
        login: Option<Cookies>,
        memory: Arc<Mutex<Memory>>,
        log: Call,
    ) -> Store<State> {
        let state = State {
            memory,
            fetch: self.fetch.clone(),
            login: login.as_ref().map(|login| login.values(&self.login_values)),
            anonymous: Cookies::of(
                &[],
                login.as_ref().map_or_else(Default::default, Cookies::engine),
            ),
            cookies: login.unwrap_or_default(),
            hosts,
            settings,
            log,
            requests: 0,
            ticks: 0,
            size: Size::default(),
        };
        let mut store = Store::new(self.component.engine(), state);
        store.limiter(|state| &mut state.size);
        store.set_epoch_deadline(1);
        // Only called when the plugin itself runs during a tick, not while it waits for the site.
        store.epoch_deadline_callback(|mut store| {
            let state = store.data_mut();
            state.ticks += 1;
            if state.ticks > MAX_TICKS {
                return Err(Limit::Work.into());
            }
            // Lets other tasks run, and is where a dropped future stops.
            Ok(UpdateDeadline::Yield(1))
        });
        store
    }

    async fn info(&self) -> Result<Info, CallError> {
        let _running = self.clock.run();
        let log = Call::new(self.target.clone());
        let mut store = self.store(Arc::default(), Arc::default(), None, Arc::default(), log);
        let instance = self.component.instantiate_async(&mut store).await?;
        Ok(instance.curiosa_plugin_site().call_get_info(&mut store).await?)
    }
}

impl Plugin {
    /// What the site is called, where it is, and what it can do.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Another number for every change of the plugin's file or settings, also if its version stays the
    /// same.
    pub fn build(&self) -> u64 {
        self.build
    }

    /// Recognises an address that someone pasted.
    pub async fn parse_url(&self, url: &str) -> Result<Option<Link>, CallError> {
        if self.needs_server() {
            return Ok(None);
        }
        let _running = self.code.clock.run();
        let mut store = self.store(None, Call::new(self.code.target.clone()));
        let instance = self.code.component.instantiate_async(&mut store).await?;
        Ok(instance.curiosa_plugin_site().call_parse_url(&mut store, url).await?)
    }

    /// The same site with other values for its settings. Those that are missing or don't fit have
    /// their defaults.
    pub fn with_settings(&self, saved: &SettingValues) -> Self {
        let settings = plugin_settings::values(&self.info.settings, saved);
        let server = plugin_settings::server_of(&settings);
        // What it returned with other settings can be wrong.
        let mut build = DefaultHasher::new();
        (self.build, &settings).hash(&mut build);
        let hosts = |hosts: &Hosts| Arc::new(hosts.clone().with_server(server));
        // What it kept can be from another server.
        let same = settings == *self.settings;
        let memory = if same { self.memory.clone() } else { Arc::default() };
        Self {
            hosts: hosts(&self.hosts),
            media: hosts(&self.media),
            build: build.finish(),
            settings: Arc::new(settings),
            memory,
            ..self.clone()
        }
    }

    /// The server from the settings, such as `https://192.0.2.1:8443`.
    pub fn server(&self) -> Option<&str> {
        plugin_settings::server_of(&self.settings)
    }

    /// Whether nothing works until someone enters the address of a server.
    fn needs_server(&self) -> bool {
        plugin_settings::has_server(&self.info) && self.server().is_none()
    }

    fn store(&self, login: Option<Cookies>, log: Call) -> Store<State> {
        let memory = login.as_ref().map_or(&self.memory, |login| &login.memory).clone();
        self.code.store(self.hosts.clone(), self.settings.clone(), login, memory, log)
    }

    /// Lists for someone who isn't looking for anything yet. `cursor` is the `next` of the page before.
    pub async fn home(
        &self,
        section: HomeSection,
        cursor: Option<String>,
    ) -> Result<VideoPage, CallError> {
        self.needs(section.feature())?;
        let mut page = call!(self, call_home, section, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// Searches the whole site.
    pub async fn search(
        &self,
        query: Query,
        cursor: Option<String>,
    ) -> Result<VideoPage, CallError> {
        self.needs(Features::SEARCH)?;
        let mut page = call!(self, call_search, query, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// Details and streams of a video, the stream to try first at the front. Call it again when the
    /// streams' addresses expire.
    ///
    /// The address of a stream can be a `data:` URI with an HLS playlist. It is there if a site has a
    /// separate playlist for each quality, so that players can switch between them.
    pub async fn video(&self, id: String) -> Result<Video, CallError> {
        let mut video = call!(self, call_get_video, id)?;
        self.check_items(std::slice::from_mut(&mut video.item));
        self.check_items(&mut video.related);
        video.performers.iter_mut().for_each(|creator| self.check_creator(creator));
        self.check_niches(&mut video.niches);
        if let Ok(media) = &mut video.media {
            self.check_media(media);
            // At the same time, because someone waits for the video.
            let mut intro = Media { intro: media.intro.take(), ..media.clone() };
            tokio::join!(
                adaptive::add(&*self.code.fetch, &self.media, &mut media.streams),
                self.code.intros.check(self, &video.item.id, &mut intro, MAX_WAIT),
            );
            media.intro = intro.intro;
            stream::sort(&mut media.streams);
            if media.streams.is_empty() {
                video.media = Err(Error::SiteChanged("no streams on the plugin's hosts".into()));
            }
        }
        Ok(video)
    }

    /// Short videos to swipe through. If one has no streams, ask [`video`](Self::video) for them.
    pub async fn shorts(
        &self,
        source: ShortsSource,
        cursor: Option<String>,
    ) -> Result<ShortPage, CallError> {
        self.needs(match source {
            ShortsSource::Everything => Features::SHORTS,
            ShortsSource::Niche(_) => Features::NICHES,
            ShortsSource::Creator(_) => Features::CREATOR_SHORTS,
        })?;
        let mut page = call!(self, call_shorts, source, cursor)?;
        for short in &mut page.items {
            self.check_niches(&mut short.niches);
            self.check_items(std::slice::from_mut(&mut short.item));
            if let Some(media) = &mut short.media {
                self.check_media(media);
                stream::sort(&mut media.streams);
            }
            short.media.take_if(|media| media.streams.is_empty());
        }
        Ok(page)
    }

    /// Niches that fit the words, or all of them.
    pub async fn niches(
        &self,
        words: Option<String>,
        cursor: Option<String>,
    ) -> Result<NichePage, CallError> {
        self.needs(Features::NICHES)?;
        let mut page = call!(self, call_niches, words, cursor)?;
        self.check_niches(&mut page.items);
        Ok(page)
    }

    /// Details of a niche.
    pub async fn niche(&self, id: String) -> Result<Niche, CallError> {
        self.needs(Features::NICHES)?;
        let mut niche = call!(self, call_get_niche, id)?;
        self.check_niches(std::slice::from_mut(&mut niche));
        Ok(niche)
    }

    /// The niches that someone follows on the site.
    pub async fn followed_niches(&self, cursor: Option<String>) -> Result<NichePage, CallError> {
        self.needs(Features::NICHES)?;
        self.needs(Features::ACCOUNT)?;
        let mut page = call!(self, call_followed_niches, cursor)?;
        self.check_niches(&mut page.items);
        Ok(page)
    }

    /// Details of a creator.
    pub async fn creator(&self, id: String) -> Result<Creator, CallError> {
        self.needs(Features::CREATORS)?;
        let mut creator = call!(self, call_get_creator, id)?;
        self.check_creator(&mut creator.item);
        Ok(creator)
    }

    /// A creator's videos, newest first.
    pub async fn creator_videos(
        &self,
        id: String,
        cursor: Option<String>,
    ) -> Result<VideoPage, CallError> {
        self.needs(Features::CREATORS)?;
        let mut page = call!(self, call_creator_videos, id, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// Comments on a video.
    pub async fn comments(
        &self,
        video: String,
        cursor: Option<String>,
    ) -> Result<CommentPage, CallError> {
        self.needs(Features::COMMENTS)?;
        call!(self, call_comments, video, cursor)
    }

    /// The same site, but these cookies go with every request of its plugin.
    ///
    /// The site can change them, and also adds its own.
    pub fn logged_in(&self, login: Cookies) -> Self {
        Self { login: Some(login), ..self.clone() }
    }

    /// Who is logged in. Fails with [`Error::LoginRequired`] if the site does not accept the login.
    pub async fn account(&self) -> Result<Account, CallError> {
        self.needs(Features::ACCOUNT)?;
        call!(self, call_get_account)
    }

    /// The videos that someone saved on the site, the last one first.
    pub async fn favourites(&self, cursor: Option<String>) -> Result<VideoPage, CallError> {
        self.needs(Features::FAVOURITES)?;
        let mut page = call!(self, call_favourites, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// The creators that someone follows on the site.
    pub async fn subscriptions(&self, cursor: Option<String>) -> Result<CreatorPage, CallError> {
        self.needs(Features::SUBSCRIPTIONS)?;
        let mut page = call!(self, call_subscriptions, cursor)?;
        page.items.iter_mut().for_each(|creator| self.check_creator(creator));
        Ok(page)
    }

    /// The videos of all those creators together, the newest first.
    pub async fn new_videos(&self, cursor: Option<String>) -> Result<VideoPage, CallError> {
        self.needs(Features::NEW_VIDEOS)?;
        let mut page = call!(self, call_new_videos, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// The videos that someone watched on the site, the last one first.
    pub async fn watch_history(&self, cursor: Option<String>) -> Result<VideoPage, CallError> {
        self.needs(Features::WATCH_HISTORY)?;
        let mut page = call!(self, call_watch_history, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// The videos that the site says were made with AI, the newest first.
    pub async fn ai_videos(&self, cursor: Option<String>) -> Result<VideoPage, CallError> {
        self.needs(Features::AI_VIDEOS)?;
        let mut page = call!(self, call_ai_videos, cursor)?;
        self.check_items(&mut page.items);
        Ok(page)
    }

    /// About how many videos the site has.
    pub async fn library_size(&self) -> Result<u64, CallError> {
        self.needs(Features::LIBRARY_SIZE)?;
        call!(self, call_library_size)
    }

    /// Tells the site how far someone watched a video, in seconds.
    pub async fn report_watched(
        &self,
        video: String,
        position: u32,
        duration: Option<u32>,
    ) -> Result<(), CallError> {
        self.needs(Features::REPORT_WATCHED)?;
        call!(self, call_report_watched, video, position, duration)
    }

    /// Tells the site that someone watches a video. The ticket is the `view_ticket` of the [`Video`].
    pub async fn report_view(
        &self,
        video: String,
        ticket: Option<String>,
    ) -> Result<(), CallError> {
        self.needs(Features::REPORT_VIEW)?;
        call!(self, call_report_view, video, ticket)
    }

    /// Likes a video on the site, or takes that back.
    pub async fn set_liked(&self, video: String, liked: bool) -> Result<(), CallError> {
        self.needs(Features::SET_LIKED)?;
        call!(self, call_set_liked, video, liked)
    }

    /// Follows a creator or niche on the site, or stops that.
    pub async fn set_subscribed(
        &self,
        target: FollowTarget,
        subscribed: bool,
    ) -> Result<(), CallError> {
        self.needs(Features::SET_SUBSCRIBED)?;
        call!(self, call_set_subscribed, target, subscribed)
    }

    /// Forgets the intro of a video if it isn't really there. Only needed for streams that came with a
    /// list, because [`video`](Self::video) does it too.
    pub async fn check_intro(&self, id: &str, media: &mut Media) {
        self.code.intros.check(self, id, media, MAX_WAIT_AHEAD).await;
    }

    /// Downloads a thumbnail or avatar.
    pub async fn image(&self, url: &str) -> Result<Vec<u8>, RequestError> {
        // No AVIF, because the app cannot decode it, and servers send the first type that they have.
        let accept = "image/webp,image/png,image/*;q=0.8,*/*;q=0.5";
        let mut headers = vec![Header { name: "accept".into(), value: accept.into() }];
        // Some servers refuse pictures without it. As in a browser, it only names the site.
        if let Some(value) = site_address(&self.info, self.server()) {
            headers.push(Header { name: "referer".into(), value: value + "/" });
        }
        let request = http::Request {
            method: Method::Get,
            url: self.media.check(url)?,
            headers,
            body: vec![],
            cookies: self.media_login(),
        };
        let picture = async {
            let (_, response) = http::send(&*self.code.fetch, &self.media, request).await?;
            match response.status {
                200..=299 => response.body.read(http::MAX_BODY).await,
                status => Err(RequestError::Status(status)),
            }
        };
        tokio::time::timeout(MAX_CALL, picture).await.unwrap_or(Err(RequestError::TimedOut))
    }

    /// Opens a part of a video. Returns its address after redirects too.
    pub async fn open(
        &self,
        url: &str,
        headers: &[Header],
    ) -> Result<(String, Response), RequestError> {
        // The client has its own.
        let headers = headers.iter().filter(|header| !http::is_ours(&header.name));
        let request = http::Request {
            method: Method::Get,
            url: self.media.check(url)?,
            headers: headers.cloned().collect(),
            body: vec![],
            cookies: self.media_login(),
        };
        let (url, response) = http::send(&*self.code.fetch, &self.media, request).await?;
        Ok((url.into(), response))
    }

    /// The login for pictures and streams, or nothing. Whatever it has only goes to the hosts that it is
    /// from, so media hosts get none of it.
    fn media_login(&self) -> Cookies {
        let needed = self.info.features.contains(Features::MEDIA_LOGIN);
        self.login.clone().filter(|_| needed).unwrap_or_default()
    }

    fn needs(&self, feature: Features) -> Result<(), CallError> {
        let has = self.info.features.contains(feature);
        if has { Ok(()) } else { Err(Error::Unsupported.into()) }
    }

    /// The app opens these addresses, so a plugin could use them to send data to anyone.
    fn is_allowed(&self, url: &str) -> bool {
        let allowed = Url::parse(url).is_ok_and(|url| self.media.allow(&url));
        if !allowed {
            // The path can say what someone watches.
            let host = Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_owned));
            log::warn!(
                "{}: left out an address on {}, which the plugin does not declare",
                self.info.id,
                host.as_deref().unwrap_or("no host")
            );
        }
        allowed
    }

    fn check_media(&self, media: &mut Media) {
        media.streams.retain(|stream| self.is_allowed(&stream.url));
        media.subtitles.retain(|subtitle| self.is_allowed(&subtitle.url));
    }

    fn check(&self, url: &mut Option<String>) {
        url.take_if(|url| !self.is_allowed(url));
    }

    fn check_items(&self, items: &mut [VideoItem]) {
        for item in items {
            self.check(&mut item.thumbnail);
            self.check(&mut item.preview);
            self.check(&mut item.animation);
            if let Some(creator) = &mut item.creator {
                self.check_creator(creator);
            }
        }
    }

    fn check_niches(&self, niches: &mut [Niche]) {
        niches.iter_mut().for_each(|niche| self.check(&mut niche.picture));
    }

    fn check_creator(&self, creator: &mut CreatorItem) {
        self.check(&mut creator.avatar);
    }
}

/// Where a site is: the server from the settings, or else the first of its hosts. Without a slash at
/// the end.
pub fn site_address(info: &Info, server: Option<&str>) -> Option<String> {
    let host = info.site_hosts.iter().find(|host| !host.starts_with('*'));
    server.map(str::to_owned).or_else(|| Some(format!("https://{}", host?)))
}

/// What a plugin keeps between calls. Never on disk.
#[derive(Default)]
pub(crate) struct Memory(HashMap<String, (String, Instant)>);

impl Memory {
    const MAX_NAMES: usize = 16;
    const MAX_NAME: usize = 32;
    const MAX_VALUE: usize = 8000;

    fn remember(&mut self, name: String, value: String, time: Duration) {
        let now = Instant::now();
        self.0.retain(|other, (_, until)| *other != name && *until > now);
        let fits = name.len() <= Self::MAX_NAME && value.len() <= Self::MAX_VALUE;
        // The system's clock may not go that far.
        if let Some(until) = now.checked_add(time)
            && fits
            && self.0.len() < Self::MAX_NAMES
        {
            self.0.insert(name, (value, until));
        }
    }

    fn recall(&self, name: &str) -> Option<String> {
        let (value, until) = self.0.get(name)?;
        (*until > Instant::now()).then(|| value.clone())
    }
}

/// What belongs to one call.
struct State {
    /// Belongs to the login if there is one, so that nothing of one account gets into another.
    memory: Arc<Mutex<Memory>>,
    fetch: Arc<dyn Fetch>,
    cookies: Cookies,
    /// For the requests without someone's login.
    anonymous: Cookies,
    /// If someone is logged in, the cookies that the plugin may see, by name.
    login: Option<Vec<(String, String)>>,
    hosts: Arc<Hosts>,
    settings: Arc<SettingValues>,
    log: Call,
    requests: u32,
    ticks: u32,
    size: Size,
}

impl HasData for State {
    type Data<'a> = &'a mut Self;
}

/// How much one call uses. A plugin can have many memories and tables, so this counts all of them.
#[derive(Default)]
struct Size {
    memory: usize,
    tables: usize,
}

impl Size {
    fn grow(all: &mut usize, current: usize, desired: usize, max: usize) -> wasmtime::Result<bool> {
        let new = all.saturating_add(desired.saturating_sub(current));
        if new > max {
            return Err(Limit::Memory.into());
        }
        *all = new;
        Ok(true)
    }
}

impl ResourceLimiter for Size {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Self::grow(&mut self.memory, current, desired, MAX_MEMORY)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Self::grow(&mut self.tables, current, desired, MAX_TABLES)
    }
}

impl wit::types::Host for State {}
impl wit::http::Host for State {
    fn set_cookie(&mut self, url: String, name: String, value: String) -> Result<(), RequestError> {
        let url = self.hosts.check(&url)?;
        self.anonymous.set(&url, &name, &value)?;
        self.cookies.set(&url, &name, &value)
    }

    fn logged_in(&mut self) -> bool {
        self.login.is_some()
    }

    fn login_value(&mut self, name: String) -> Option<String> {
        self.login.as_ref()?.iter().find(|(allowed, _)| *allowed == name).map(|(_, v)| v.clone())
    }
}

impl<T: Send> wit::http::HostWithStore<T> for State {
    async fn send(
        accessor: &Accessor<T, Self>,
        request: wit::http::Request,
    ) -> Result<wit::http::Response, RequestError> {
        let wit::http::Request { method, url, headers, body, anonymous } = request;
        let (fetch, hosts, cookies, count, log, has_login) = accessor.with(|mut access| {
            let state = access.get();
            state.requests += 1;
            let has_login = state.login.is_some();
            let cookies = if anonymous { &state.anonymous } else { &state.cookies };
            (
                state.fetch.clone(),
                state.hosts.clone(),
                cookies.clone(),
                state.requests,
                state.log.clone(),
                has_login,
            )
        });
        if count > MAX_REQUESTS {
            return Err(RequestError::NotAllowed("more requests".into()));
        }
        let timed = log.request(count, method, &url, anonymous);
        let answer = async {
            let first = hosts.check(&url)?;
            let request = http::Request { method, url: first.clone(), headers, body, cookies };
            let (url, response) = http::send(&*fetch, &hosts, request).await?;
            let answer = plugin_log::answer(&response, (url != first).then_some(url.as_str()));
            let http::Response { status, headers, body, about } = response;
            let body = body.read(http::MAX_BODY).await?;
            let response = wit::http::Response { url: url.into(), status, headers, body };
            Ok((response, answer, about))
        };
        match answer.await {
            Ok((response, answer, about)) => {
                timed.end(format!("{answer}, {} kB", response.body.len().div_ceil(1000)));
                if !about.is_empty() {
                    log.about(count, &about);
                }
                let refusal = plugin_log::refusal(&url, &response, has_login);
                if let Some(refusal) = refusal {
                    log.about(count, &refusal);
                }
                Ok(response)
            }
            Err(error) => {
                timed.end(plugin_log::request_error(&error));
                Err(error)
            }
        }
    }
}

impl wit::settings::Host for State {
    fn get(&mut self, id: String) -> Option<wit::types::SettingValue> {
        self.settings.get(&id).cloned().map(Into::into)
    }
}

impl wit::host::Host for State {
    fn log(&mut self, level: wit::host::Level, message: String) {
        let secrets = self.login.iter().flatten().map(|(_, value)| value.as_str());
        self.log.message(level, &message, secrets);
    }

    fn log_level(&mut self) -> Option<wit::host::Level> {
        self.log.level()
    }

    fn now(&mut self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
    }

    fn remember(&mut self, name: String, value: String, seconds: u32) {
        let mut memory = self.memory.lock().unwrap_or_else(PoisonError::into_inner);
        memory.remember(name, value, Duration::from_secs(seconds.into()));
    }

    fn recall(&mut self, name: String) -> Option<String> {
        let memory = self.memory.lock();
        memory.unwrap_or_else(PoisonError::into_inner).recall(&name)
    }
}

/// Interrupts plugins that compute for too long. Sleeps while none of them runs.
struct Clock(Arc<Ticks>);

#[derive(Default)]
struct Ticks {
    state: Mutex<TicksState>,
    changed: Condvar,
}

#[derive(Default)]
struct TicksState {
    running: usize,
    stop: bool,
}

impl Ticks {
    fn lock(&self) -> MutexGuard<'_, TicksState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock {
    fn start(engine: Engine) -> std::io::Result<Arc<Self>> {
        let ticks = Arc::<Ticks>::default();
        let clock = Self(ticks.clone());
        std::thread::Builder::new().name("plugin clock".into()).spawn(move || {
            loop {
                let idle = |state: &mut TicksState| state.running == 0 && !state.stop;
                let state = ticks.changed.wait_while(ticks.lock(), idle);
                if state.unwrap_or_else(PoisonError::into_inner).stop {
                    break;
                }
                std::thread::sleep(TICK);
                engine.increment_epoch();
            }
        })?;
        Ok(Arc::new(clock))
    }

    /// Ticks until the result is dropped.
    fn run(&self) -> Running<'_> {
        self.0.lock().running += 1;
        self.0.changed.notify_one();
        Running(&self.0)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.0.lock().stop = true;
        self.0.changed.notify_one();
    }
}

struct Running<'a>(&'a Ticks);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.lock().running -= 1;
    }
}

#[cfg(test)]
mod tests {
    use wasmtime::{Memory, MemoryType, RefType, Table, TableType};

    use super::*;

    fn store() -> Store<Size> {
        let mut store = Store::new(&Engine::default(), Size::default());
        store.limiter(|size| size);
        store
    }

    #[test]
    fn counts_all_memories_together() {
        let mut store = store();
        // 64 KiB per page.
        let half = u32::try_from((MAX_MEMORY / 2) >> 16).unwrap();
        let kind = |pages| MemoryType::new(pages, None).unwrap();
        let first = Memory::new(&mut store, kind(half)).unwrap();
        Memory::new(&mut store, kind(half - 1)).unwrap();
        first.grow(&mut store, 1).unwrap();
        assert!(first.grow(&mut store, 1).is_err());
        assert!(Memory::new(&mut store, kind(1)).is_err());
    }

    #[test]
    fn counts_all_tables_together() {
        let mut store = store();
        let half = u32::try_from(MAX_TABLES / 2).unwrap();
        let mut table = |size| {
            let kind = TableType::new(RefType::FUNCREF, size, None).unwrap();
            Table::new(&mut store, kind, wasmtime::Ref::Func(None))
        };
        table(half).unwrap();
        table(half).unwrap();
        assert!(table(1).is_err());
    }
}
