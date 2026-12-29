//! Plugin repos: their index, their addresses, and the check of a signed plugin. Without network or
//! disk. The format is in `docs/plugin-repos.md`.

use std::collections::HashSet;
use std::sync::Arc;

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Fetch, LoadError, Plugin, Runtime};

/// The version of the plugin interface that this app has: the major and minor one of `plugin.wit`.
pub const API: &str = "0.8";

/// The repo with our own plugins.
pub const OWN_REPO: &str = "https://github.com/ladysharkyshark/curiosa-plugins";

/// The key that our own plugins are signed with, as minisign prints it. Apps only take
/// updates that are signed with the key they know, so this can't change.
pub const OWN_KEY: &str = "U0yRY5ghJemd2RPDZfQ5xWX/NCj/L0AwzvRkwa78BLYmCgkRFKnoXw8U";

/// The name of the index in a repo.
pub const INDEX_FILE: &str = "index.json";

/// The only format of the index so far.
pub const INDEX_FORMAT: u32 = 1;

/// The longest index, in bytes.
pub const MAX_INDEX: usize = 1 << 20;

/// The longest plugin, in bytes.
pub const MAX_PLUGIN: usize = 16 << 20;

/// What a repo offers. It isn't signed: what counts is in the signed plugins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// [`INDEX_FORMAT`].
    pub format: u32,
    /// What the repo is called.
    pub name: String,
    /// One for each site.
    pub plugins: Vec<IndexPlugin>,
}

/// A plugin in an [`Index`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexPlugin {
    /// The same as in the plugin.
    pub id: String,
    /// What the site is called.
    pub name: String,
    /// The public key of the author, as minisign prints it.
    pub key: String,
    /// In any order.
    pub releases: Vec<Release>,
}

/// One file of a plugin. Published ones never change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Higher is newer.
    pub version: u32,
    /// The [`API`] that it was compiled for.
    pub api: String,
}

/// Why an index can't be used.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// It isn't JSON, or something is missing.
    #[error("the index can't be read: {0}")]
    Json(#[from] serde_json::Error),
    /// Only a newer version of the app knows this format.
    #[error("the index has the format {0}, which this version of the app doesn't know")]
    Format(u32),
    /// A plugin has an ID that isn't allowed.
    #[error("{0:?} is not an ID for a plugin")]
    Id(String),
    /// Two plugins have the same ID, or two releases of a plugin the same version.
    #[error("the index has {0} twice")]
    Twice(String),
}

impl Index {
    /// Reads an `index.json`. Fields that it doesn't know are ignored.
    pub fn parse(json: &[u8]) -> Result<Self, IndexError> {
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        // First, because everything else can be different in another one.
        let Format { format } = serde_json::from_slice(json)?;
        if format != INDEX_FORMAT {
            return Err(IndexError::Format(format));
        }
        let index: Self = serde_json::from_slice(json)?;
        let mut ids = HashSet::new();
        for plugin in &index.plugins {
            if !is_id(&plugin.id) {
                return Err(IndexError::Id(plugin.id.clone()));
            }
            if !ids.insert(&plugin.id) {
                return Err(IndexError::Twice(plugin.id.clone()));
            }
            let mut versions = HashSet::new();
            if let Some(twice) = plugin.releases.iter().find(|r| !versions.insert(r.version)) {
                return Err(IndexError::Twice(format!("{} {}", plugin.id, twice.version)));
            }
        }
        Ok(index)
    }
}

impl IndexPlugin {
    /// The newest release for a version of the plugin interface, usually [`API`].
    pub fn newest(&self, api: &str) -> Option<&Release> {
        let releases = self.releases.iter().filter(|release| release.api == api);
        releases.max_by_key(|release| release.version)
    }
}

/// Whether this can be the ID of a plugin. IDs are in the names of files, so not everything can.
pub fn is_id(id: &str) -> bool {
    let fine = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    (1..=32).contains(&id.len()) && id.bytes().all(fine)
}

/// The name of a plugin's file in a repo. The signature has the same name with `.minisig` after it.
/// `None` if it isn't an ID.
pub fn file_name(id: &str, version: u32) -> Option<String> {
    is_id(id).then(|| format!("{id}-{version}.wasm"))
}

/// Where a repo is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoAddress {
    address: String,
    folder: Url,
}

/// Why something isn't the address of a repo.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    /// Not an address at all.
    #[error("this is not an address")]
    Invalid,
    /// It starts with something else than `https://`.
    #[error("the address has to start with https://")]
    NotHttps,
    /// A name, a password, or something after a `?` or `#`.
    #[error("the address may not have a login, a question mark or a hash sign")]
    Extra,
    /// It is on GitHub or GitLab, but not the main page of a repository.
    #[error("this is not the main page of a repository")]
    NotARepository,
}

impl RepoAddress {
    /// Takes what someone pasted: a repository on GitHub or GitLab, or the folder with the index.
    pub fn parse(pasted: &str) -> Result<Self, AddressError> {
        let pasted = pasted.trim();
        // The apps show addresses without it.
        let short = pasted.contains('.') && !pasted.contains("://") && !pasted.contains('@');
        let url = if short { Url::parse(&format!("https://{pasted}")) } else { Url::parse(pasted) };
        let mut url = url.map_err(|_| AddressError::Invalid)?;
        if url.scheme() != "https" {
            return Err(AddressError::NotHttps);
        }
        let login = !url.username().is_empty() || url.password().is_some();
        if login || url.query().is_some() || url.fragment().is_some() {
            return Err(AddressError::Extra);
        }
        let path = url.path().trim_end_matches('/').to_owned();
        let host = url.host_str().unwrap_or_default();
        let site = match host.strip_prefix("www.").unwrap_or(host) {
            site @ ("github.com" | "gitlab.com") if url.port().is_none() => site.to_owned(),
            _ => {
                url.set_path(&format!("{path}/"));
                return Ok(Self { address: url.to_string(), folder: url });
            }
        };
        let path = path.strip_suffix(".git").unwrap_or(&path);
        let parts: Vec<_> = path.split('/').skip(1).collect();
        // GitLab has groups in groups, and `-` before what isn't a name.
        let fine = match site.as_str() {
            "github.com" => parts.len() == 2,
            _ => parts.len() >= 2 && !parts.contains(&"-"),
        };
        if !fine || parts.iter().any(|part| part.is_empty()) {
            return Err(AddressError::NotARepository);
        }
        let folder = match site.as_str() {
            "github.com" => format!("https://raw.githubusercontent.com{path}/HEAD/"),
            _ => format!("https://gitlab.com{path}/-/raw/HEAD/"),
        };
        let folder = Url::parse(&folder).map_err(|_| AddressError::Invalid)?;
        Ok(Self { address: format!("https://{site}{path}"), folder })
    }

    /// The address to show and to keep.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The folder that has the index and the plugins. Ends with a slash.
    pub fn folder(&self) -> &Url {
        &self.folder
    }

    /// Where the index is.
    pub fn index(&self) -> Url {
        self.file(INDEX_FILE)
    }

    /// Where a plugin is. Its signature has `.minisig` after that. `None` if it isn't an ID.
    pub fn plugin(&self, id: &str, version: u32) -> Option<Url> {
        Some(self.file(&file_name(id, version)?))
    }

    /// Only for names that are safe in a path.
    fn file(&self, name: &str) -> Url {
        let mut url = self.folder.clone();
        url.set_path(&format!("{}{name}", self.folder.path()));
        url
    }
}

/// Why a signed plugin is refused.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    /// The public key isn't one of minisign's.
    #[error("the author's key can't be read")]
    Key,
    /// The signature isn't one of minisign's.
    #[error("the signature can't be read")]
    Signature,
    /// It is signed, but with another key.
    #[error("it is signed with another key")]
    OtherKey,
    /// The file is not the one that was signed.
    #[error("the file doesn't match its signature")]
    Changed,
    /// It says that it is another plugin or version than the index says.
    #[error("it says that it is {id} {version}")]
    Mismatch {
        /// The ID in the plugin.
        id: String,
        /// The version in the plugin.
        version: u32,
    },
    /// It is signed, but doesn't work with this app.
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// Checks that a file is signed with a key.
fn verify(wasm: &[u8], signature: &str, key: &str) -> Result<(), PluginError> {
    let key = PublicKey::from_base64(key).map_err(|_| PluginError::Key)?;
    let signature = Signature::decode(signature).map_err(|_| PluginError::Signature)?;
    // Not the old kind of signature, which minisign no longer makes by itself.
    key.verify(wasm, &signature, false).map_err(|error| match error {
        // There are two kinds of keys, and a signature of the other kind has the wrong algorithm.
        minisign_verify::Error::UnexpectedKeyId | minisign_verify::Error::UnexpectedAlgorithm => {
            PluginError::OtherKey
        }
        minisign_verify::Error::InvalidSignature => PluginError::Changed,
        _ => PluginError::Signature,
    })
}

impl Runtime {
    /// Loads a plugin from a repo, if it is signed with the key, and is the plugin and the version that
    /// the index says.
    ///
    /// `signature` is what is in the `.minisig` file. The signature is checked before anything else
    /// looks at the file.
    pub async fn load_signed(
        &self,
        wasm: Vec<u8>,
        signature: &str,
        key: &str,
        id: &str,
        version: u32,
        fetch: Arc<dyn Fetch>,
    ) -> Result<Plugin, PluginError> {
        verify(&wasm, signature, key)?;
        let plugin = self.load(wasm, fetch).await?;
        let info = plugin.info();
        if !is_id(id) || info.id != id || info.version != version {
            return Err(PluginError::Mismatch { id: info.id.clone(), version: info.version });
        }
        Ok(plugin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typing mistake would refuse every update of our own plugins.
    #[test]
    fn our_own_key_can_be_read() {
        assert!(PublicKey::from_base64(OWN_KEY).is_ok());
    }

    /// If this fails, the interface changed. See "Format" in `docs/plugin-repos.md`.
    #[test]
    fn the_interface_only_changes_with_its_version() {
        // Comments don't change anything for plugins.
        let code = |text: &str| {
            let lines = text.lines().map(|line| line.split("//").next().unwrap_or_default().trim());
            lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
        };
        let now = code(include_str!("../../curiosa-plugin/wit/plugin.wit"));
        assert!(
            now.starts_with(&format!("package curiosa:plugin@{API}.")),
            "`API` has to be the version in plugin.wit"
        );
        let file = format!("{}/tests/interface/{API}.wit", env!("CARGO_MANIFEST_DIR"));
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            now == code(&saved),
            "plugin.wit changed, so plugins that are already published can stop working. Give it a \
             new minor version, change `API`, and save a copy of it as {file}"
        );
    }

    const INDEX: &str = r#"{
        "format": 1, "name": "Test", "more": 1,
        "plugins": [{ "id": "a-1", "name": "A", "key": "RW", "more": 1, "releases": [
            { "version": 2, "api": "0.1", "more": 1 },
            { "version": 9, "api": "0.1" },
            { "version": 10, "api": "0.2" }
        ]}]
    }"#;

    #[test]
    fn picks_the_newest_release_that_fits() {
        let index = Index::parse(INDEX.as_bytes()).unwrap();
        let newest = |api| index.plugins[0].newest(api).map(|release| release.version);
        assert_eq!((newest("0.1"), newest("0.2"), newest("0.3")), (Some(9), Some(10), None));
        let json = serde_json::to_vec(&index).unwrap();
        assert_eq!(Index::parse(&json).unwrap(), index);
    }

    #[test]
    fn refuses_a_bad_index() {
        let parse = |from: &str, to: &str| Index::parse(INDEX.replace(from, to).as_bytes());
        assert!(matches!(Index::parse(b"<html>"), Err(IndexError::Json(_))));
        assert!(matches!(parse("\"key\"", "\"kee\""), Err(IndexError::Json(_))));
        // Whatever else it has.
        let newer = Index::parse(br#"{ "format": 2, "sites": {} }"#);
        assert!(matches!(newer, Err(IndexError::Format(2))));
        assert!(matches!(parse("a-1", "../x"), Err(IndexError::Id(id)) if id == "../x"));
        assert!(matches!(parse("\"version\": 2", "\"version\": 9"), Err(IndexError::Twice(_))));
        assert!(parse("\"version\": 2", "\"version\": -2").is_err());
    }

    #[test]
    fn only_makes_safe_names() {
        assert_eq!(file_name("a-1", 3).unwrap(), "a-1-3.wasm");
        for id in ["", "../x", "a/b", "a.b", "A", "é", "a b", "a%2f", &"a".repeat(33)] {
            assert_eq!(file_name(id, 1), None, "{id}");
        }
    }

    #[test]
    fn finds_the_raw_files() {
        let github = "https://raw.githubusercontent.com/Owner/repo.x/HEAD/";
        let gitlab = "https://gitlab.com/group/sub/repo/-/raw/HEAD/";
        for (pasted, address, folder) in [
            (" https://github.com/Owner/repo.x\n", "https://github.com/Owner/repo.x", github),
            ("https://www.github.com/Owner/repo.x/", "https://github.com/Owner/repo.x", github),
            ("github.com/Owner/repo.x", "https://github.com/Owner/repo.x", github),
            ("https://github.com/Owner/repo.x.git", "https://github.com/Owner/repo.x", github),
            ("https://gitlab.com/group/sub/repo", "https://gitlab.com/group/sub/repo", gitlab),
            ("https://a.test/b", "https://a.test/b/", "https://a.test/b/"),
            ("https://a.test:8443", "https://a.test:8443/", "https://a.test:8443/"),
        ] {
            let repo = RepoAddress::parse(pasted).unwrap();
            assert_eq!((repo.address(), repo.folder().as_str()), (address, folder));
            // What is kept has to lead to the same place.
            assert_eq!(RepoAddress::parse(address), Ok(repo.clone()));
            assert_eq!(repo.index().as_str(), format!("{folder}index.json"));
            assert_eq!(repo.plugin("a", 3).unwrap().as_str(), format!("{folder}a-3.wasm"));
            assert_eq!(repo.plugin("../a", 3), None);
        }
    }

    #[test]
    fn refuses_other_addresses() {
        use AddressError::{Extra, Invalid, NotARepository, NotHttps};
        for (pasted, error) in [
            ("", Invalid),
            ("someone/plugins", Invalid),
            ("http://github.com/a/b", NotHttps),
            ("file:///home/a", NotHttps),
            ("git@github.com:a/b", Invalid),
            ("ssh://git@github.com/a/b", NotHttps),
            ("https://a:b@a.test/", Extra),
            ("https://a.test/?a", Extra),
            ("https://a.test/#a", Extra),
            ("https://github.com/a", NotARepository),
            ("https://github.com/a/b/tree/main", NotARepository),
            ("https://github.com//b", NotARepository),
            ("https://gitlab.com/a/b/-/tree/main", NotARepository),
        ] {
            assert_eq!(RepoAddress::parse(pasted), Err(error), "{pasted}");
        }
    }
}
