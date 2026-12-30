//! The app's way into the core.

use std::path::PathBuf;
use std::sync::Arc;

use curiosa_core::types::{Codec, Error, Link, RequestError};
use curiosa_core::{
    CallError, Library, LibraryError, SettingError, Setup, StartError, l10n, words,
};
use wasmtime::{Cache, CacheConfig, Config};

use crate::known::{Known, Person, Preview};
use crate::run::run;

/// The key of this app's own setting in the library. Linux has a password under another one.
const LOCK: &str = "phone_lock";

/// The sites and the library. There is only one of these.
#[derive(uniffi::Object)]
pub struct Core {
    pub(crate) core: curiosa_core::Core,
    pub(crate) known: Arc<Known>,
    /// The folder for downloads.
    pub(crate) downloads: PathBuf,
}

/// Where everything is.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Folders {
    /// For what has to stay.
    pub data: String,
    /// For compiled plugins. Android empties it when the app is updated.
    pub code: String,
    /// With the plugins that come with the app.
    pub plugins: String,
}

/// How a video is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
#[allow(missing_docs, reason = "their names say it")]
pub enum VideoCodec {
    H264,
    H265,
    Vp9,
    Av1,
}

impl From<VideoCodec> for Codec {
    fn from(codec: VideoCodec) -> Self {
        match codec {
            VideoCodec::H264 => Self::H264,
            VideoCodec::H265 => Self::H265,
            VideoCodec::Vp9 => Self::Vp9,
            VideoCodec::Av1 => Self::Av1,
        }
    }
}

/// What kind of problem it is, for what the app can do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ProblemKind {
    /// Someone has to log in first, or again.
    Login,
    /// It isn't there, or not any more.
    Gone,
    /// There is no connection, or it is too slow.
    Connection,
    /// Anything else.
    Other,
}

/// Why something didn't work, in words for people.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum Problem {
    /// A site or its plugin.
    #[error("{words}")]
    Site {
        /// What can be done about it.
        kind: ProblemKind,
        /// What to say.
        words: String,
    },
    /// What someone entered.
    #[error("{words}")]
    Entered {
        /// What is wrong with it.
        words: String,
    },
    /// The library on this phone.
    #[error("{words}")]
    Library {
        /// What to say.
        words: String,
    },
    /// The app can't start.
    #[error("{words}")]
    Start {
        /// What to say.
        words: String,
    },
}

impl From<LibraryError> for Problem {
    fn from(error: LibraryError) -> Self {
        Self::Library { words: l10n().library_problem(error.to_string()) }
    }
}

impl From<SettingError> for Problem {
    fn from(error: SettingError) -> Self {
        Self::Entered { words: words::setting_error(&error) }
    }
}

impl From<StartError> for Problem {
    fn from(error: StartError) -> Self {
        Self::Start { words: l10n().cant_start_because(error.to_string()) }
    }
}

impl Problem {
    /// `name` is that of the site.
    pub fn of_site(name: &str, error: &CallError) -> Self {
        let kind = match error {
            CallError::LoggedOut
            | CallError::LoginExpired
            | CallError::Site(Error::LoginRequired) => ProblemKind::Login,
            CallError::Site(Error::NotFound | Error::Request(RequestError::Status(404 | 410))) => {
                ProblemKind::Gone
            }
            CallError::TimedOut
            | CallError::Site(Error::Request(RequestError::TimedOut | RequestError::Network(_))) => {
                ProblemKind::Connection
            }
            _ => ProblemKind::Other,
        };
        Self::Site { kind, words: words::error(name, error) }
    }
}

/// What someone can change.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Settings {
    /// Whether videos that were made with AI stay out of all lists.
    pub hide_ai: bool,
    /// The best quality to play, such as 720, or `None` to choose it automatically.
    pub max_height: Option<u32>,
    /// Whether new videos stay out of the history.
    pub history_paused: bool,
    /// Whether shorts play without sound.
    pub shorts_muted: bool,
    /// The best quality to download, or `None` for the best that there is.
    pub download_height: Option<u32>,
    /// How many downloads run together.
    pub downloads_at_once: u32,
    /// Whether a list can play a bit of a video.
    pub previews: bool,
    /// Whether the app is incognito at every start.
    pub start_incognito: bool,
    /// Whether someone has to unlock the app.
    pub lock: bool,
    /// All sites, by name.
    pub sites: Vec<SiteSwitch>,
}

/// A site that someone can turn off.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SiteSwitch {
    /// The ID of the site.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// Whether it is in lists and searches.
    pub on: bool,
    /// How many places it gets in lists with other sites.
    pub share: Share,
}

/// A site on the first page of a new app.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct WelcomeSite {
    /// The ID of the site.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What it has, in words.
    pub has: String,
}

/// How many places a site gets in lists with several sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Share {
    /// Half as many as usual.
    Less,
    /// As many as fit to its size.
    Normal,
    /// Twice as many as usual.
    More,
}

impl From<curiosa_core::Share> for Share {
    fn from(share: curiosa_core::Share) -> Self {
        match share {
            curiosa_core::Share::Less => Self::Less,
            curiosa_core::Share::Normal => Self::Normal,
            curiosa_core::Share::More => Self::More,
        }
    }
}

/// What is at an address.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Found {
    /// A video.
    Video {
        /// The ID of the site.
        site: String,
        /// The video's ID there.
        id: String,
    },
    /// Someone's page.
    Creator {
        /// Who. The name isn't known yet, so it is empty.
        person: Person,
    },
    /// A niche. Its name isn't known yet either.
    Niche {
        /// The ID of the site.
        site: String,
        /// The niche's ID there.
        id: String,
    },
}

#[cfg(not(feature = "made-up"))]
fn sites() -> Vec<Arc<dyn curiosa_core::Site>> {
    vec![]
}

#[cfg(feature = "made-up")]
use crate::made_up::sites;

#[uniffi::export]
impl Core {
    /// Opens the library, and loads the plugins. Takes a moment.
    #[uniffi::constructor]
    pub async fn open(
        folders: Folders,
        slow_codecs: Vec<VideoCodec>,
    ) -> Result<Arc<Self>, Problem> {
        run(async move {
            let data = PathBuf::from(folders.data);
            let library = Library::open(&data.join("library.db"))?;
            let mut cache = CacheConfig::new();
            cache.with_directory(folders.code);
            let mut wasmtime = Config::new();
            match Cache::new(cache) {
                Ok(cache) => _ = wasmtime.cache(Some(cache)),
                // Then it is only slower.
                Err(error) => log::warn!("plugins are compiled at every start: {error:#}"),
            }
            let setup = Setup {
                bundled: Some(folders.plugins.into()),
                installed: Some(data.join("plugins-from-repos")),
                slow_codecs: slow_codecs.into_iter().map(Into::into).collect(),
                wasmtime: Some(wasmtime),
                sites: sites(),
                ..Setup::default()
            };
            #[cfg(feature = "made-up")]
            let setup = {
                let internet = setup.bundled.as_deref().map(crate::made_up_repo::internet);
                Setup { fetch: internet, ..setup }
            };
            // Its answers to most searches are errors.
            #[cfg(feature = "made-up")]
            if library.settings().sites_off.is_empty() {
                library.change_settings(|settings| settings.sites_off.push("test".into()))?;
            }
            if library.settings().starts_incognito() {
                library.set_incognito(true)?;
            }
            let core = curiosa_core::Core::load(setup, library).await?;
            for (file, error) in core.failed() {
                log::warn!("{} doesn't work: {error}", file.display());
            }
            Ok(Arc::new(Self::new(core, data.join("downloads"))))
        })
        .await
    }

    /// Which sites work, for the log.
    pub fn describe(&self) -> String {
        let sites = self.core.sites();
        let sites = sites.iter().map(|site| format!("{} {}", site.info().id, site.info().version));
        sites.collect::<Vec<_>>().join(", ")
    }

    /// The picture of a video, as the site has it.
    pub async fn thumbnail(&self, site: String, id: String) -> Result<Vec<u8>, Problem> {
        let name = self.core.site_name(&site);
        let Some(video) = self.known.get(&site, &id) else {
            let error = CallError::Site(Error::NotFound);
            return Err(Problem::of_site(&name, &error));
        };
        let core = self.core.clone();
        let picture = run(async move { core.thumbnail(&video).await }).await;
        picture.map_err(|error| Problem::of_site(&name, &Error::Request(error).into()))
    }

    /// What to play while someone looks at a video in a list, if the site has something.
    pub async fn preview(&self, site: String, id: String) -> Result<Option<Preview>, Problem> {
        let Some(video) = self.known.get(&site, &id) else { return Ok(None) };
        let item = &video.item;
        if let Some(url) = &item.preview {
            // The same as for pictures: some servers want it, and it only names the site.
            let address = self.core.site(&site).and_then(|site| site.address());
            let agent = self.core.user_agent(&site).to_owned();
            let headers = [("User-Agent".to_owned(), agent)].into_iter();
            let referer = address.map(|address| ("Referer".to_owned(), format!("{address}/")));
            return Ok(Some(Preview::Video {
                url: url.clone(),
                headers: headers.chain(referer).collect(),
                login: self.core.media_authorization(&site, url),
            }));
        }
        let Some(url) = item.animation.clone() else { return Ok(None) };
        let (name, core) = (self.core.site_name(&site), self.core.clone());
        let bytes = run(async move { core.image(&site, url).await }).await;
        let bytes =
            bytes.map_err(|error| Problem::of_site(&name, &Error::Request(error).into()))?;
        Ok(Some(Preview::Picture { bytes }))
    }

    /// The picture of a creator.
    pub async fn picture(&self, site: String, url: String) -> Result<Vec<u8>, Problem> {
        let (name, core) = (self.core.site_name(&site), self.core.clone());
        let picture = run(async move { core.image(&site, url).await }).await;
        picture.map_err(|error| Problem::of_site(&name, &Error::Request(error).into()))
    }

    /// What is at an address that someone entered or shared, if one of the sites knows it.
    pub async fn find(&self, text: String) -> Option<Found> {
        let core = self.core.clone();
        let found = run(async move { core.find(text).await }).await;
        found.ok().flatten().map(|(site, link)| match link {
            Link::Video(id) => Found::Video { site, id },
            Link::Niche(id) => Found::Niche { site, id },
            Link::Creator(id) => {
                Found::Creator { person: Person { site, id, name: String::new() } }
            }
        })
    }

    /// The settings now.
    pub fn settings(&self) -> Settings {
        let settings = self.core.library().settings();
        let sites = self.core.sites();
        let sites = sites.iter().map(|site| {
            let info = site.info();
            let on = !settings.sites_off.contains(&info.id);
            let share = settings.shares.get(&info.id).copied().unwrap_or_default().into();
            let (id, name) = (info.id.clone(), info.name.clone());
            SiteSwitch { id, name, on, share }
        });
        let mut sites: Vec<_> = sites.collect();
        sites.sort_by(|a, b| a.name.cmp(&b.name));
        Settings {
            hide_ai: settings.hide_ai,
            max_height: settings.max_height,
            history_paused: settings.history_paused,
            shorts_muted: settings.shorts_muted,
            download_height: settings.download_height,
            downloads_at_once: settings.downloads_at_once as u32,
            previews: settings.previews(),
            start_incognito: settings.starts_incognito(),
            lock: settings.has(LOCK),
            sites,
        }
    }

    /// Whether to show the welcome of a new app. Until someone goes on, nothing may ask the sites.
    pub fn wants_welcome(&self) -> bool {
        self.core.library().settings().wants_welcome()
    }

    /// Someone went on from the welcome.
    pub fn welcomed(&self) -> Result<(), Problem> {
        Ok(self.core.library().change_settings(|now| now.set_wants_welcome(false))?)
    }

    /// The sites that the welcome shows.
    pub fn welcome_sites(&self) -> Vec<WelcomeSite> {
        let sites = words::welcome_sites(&self.core).into_iter();
        sites.map(|words::WelcomeSite { id, name, has }| WelcomeSite { id, name, has }).collect()
    }

    /// Saves changed settings.
    pub fn change_settings(&self, settings: Settings) -> Result<(), Problem> {
        let changed = self.core.library().change_settings(|now| {
            now.hide_ai = settings.hide_ai;
            now.max_height = settings.max_height;
            now.history_paused = settings.history_paused;
            now.shorts_muted = settings.shorts_muted;
            now.download_height = settings.download_height;
            now.downloads_at_once = settings.downloads_at_once as usize;
            now.set_previews(settings.previews);
            now.set_starts_incognito(settings.start_incognito);
            now.put(LOCK, settings.lock);
            for SiteSwitch { id, on, share, .. } in settings.sites {
                now.sites_off.retain(|off| *off != id);
                match share {
                    Share::Less => now.shares.insert(id.clone(), curiosa_core::Share::Less),
                    Share::Normal => now.shares.remove(&id),
                    Share::More => now.shares.insert(id.clone(), curiosa_core::Share::More),
                };
                if !on {
                    now.sites_off.push(id);
                }
            }
        });
        Ok(changed?)
    }
}

impl Core {
    pub(crate) fn new(core: curiosa_core::Core, downloads: PathBuf) -> Self {
        Self { core, known: Arc::default(), downloads }
    }

    /// The same core, for something that opens videos by itself.
    pub(crate) fn share(&self) -> Self {
        let Self { core, known, downloads } = self;
        Self { core: core.clone(), known: known.clone(), downloads: downloads.clone() }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::made_up;

    #[tokio::test]
    async fn errors_have_a_kind_and_words() {
        let core = made_up::core();
        let picture = |site: &str, url: &str| core.picture(site.into(), url.into());
        let error = picture("alpha", "missing").await.unwrap_err();
        assert!(matches!(&error, Problem::Site { kind: ProblemKind::Gone, .. }), "{error}");
        assert_eq!(error.to_string(), "Alpha refused the request (error 404).");
        let error = picture("nowhere", "1").await.unwrap_err();
        assert!(matches!(&error, Problem::Site { kind: ProblemKind::Connection, .. }), "{error}");
        assert!(core.thumbnail("alpha".into(), "unknown".into()).await.is_err());
        assert!(picture("alpha", "1").await.unwrap().starts_with(&[0xff, 0xd8]));
    }

    #[tokio::test]
    async fn dropping_a_call_stops_it() {
        let core = made_up::core();
        let before = made_up::stopped();
        let call = core.picture("alpha".into(), "slow".into());
        assert!(tokio::time::timeout(Duration::from_millis(50), call).await.is_err());
        for _ in 0..200 {
            if made_up::stopped() > before {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it goes on");
    }

    #[tokio::test]
    async fn finds_what_is_at_an_address() {
        let core = made_up::core();
        let found = core.find("https://alpha.test/video/a-1".into()).await;
        assert_eq!(found, Some(Found::Video { site: "alpha".into(), id: "a-1".into() }));
        let shared = core.find("A title https://alpha.test/video/a-1".into()).await;
        assert_eq!(shared, found);
        assert_eq!(core.find("https://elsewhere.test/".into()).await, None);
    }

    #[test]
    fn settings_stay() {
        let core = made_up::core();
        let mut settings = core.settings();
        assert_eq!(settings.sites.len(), 3);
        settings.sites[1].on = false;
        settings.max_height = Some(720);
        settings.hide_ai = false;
        core.change_settings(settings.clone()).unwrap();
        assert_eq!(core.settings(), settings);
        settings.sites[1].on = true;
        core.change_settings(settings.clone()).unwrap();
        assert_eq!(core.settings(), settings);
    }

    #[tokio::test]
    async fn opens_a_library_and_keeps_compiled_plugins() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        let folders = || Folders { data: path("data"), code: path("code"), plugins: path("none") };
        let core = Core::open(folders(), vec![VideoCodec::Av1]).await.unwrap();
        assert!(folder.path().join("data/library.db").exists());
        assert!(core.wants_welcome());
        core.welcomed().unwrap();
        assert!(!core.wants_welcome());
        drop(core);
        assert!(folder.path().join("code").exists());
    }
}
