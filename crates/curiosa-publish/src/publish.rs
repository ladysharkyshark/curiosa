//! What may be published, and writing it.

use std::fmt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use curiosa_core::types::RequestError;
use curiosa_core::{
    API, Fetch, INDEX_FILE, INDEX_FORMAT, Index, IndexError, IndexPlugin, LoadError, MAX_PLUGIN,
    PluginError, Release, Request, Response, Runtime, file_name,
};

use crate::key::{Key, KeyError};

/// Why nothing was published.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("could not read {}: {}", .0.display(), .1)]
    Read(PathBuf, std::io::Error),
    #[error("could not write {}: {}", .0.display(), .1)]
    Write(PathBuf, std::io::Error),
    #[error("{} is a new repo. Say what it is called with --name", .0.display())]
    NoName(PathBuf),
    #[error("could not read index.json: {0}")]
    Index(IndexError),
    #[error("could not write index.json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{}: {}", .0.display(), .1)]
    Load(PathBuf, LoadError),
    #[error("{}: {:?} is not an ID. Use only a-z, 0-9 and -, and at most 32 characters", .0.display(), .1)]
    Id(PathBuf, String),
    #[error("{} is larger than {} MiB", .0.display(), MAX_PLUGIN >> 20)]
    TooLarge(PathBuf),
    #[error("could not start WebAssembly: {0}")]
    Runtime(String),
    #[error("{0}")]
    Refused(Refusals),
    #[error(transparent)]
    Key(#[from] KeyError),
    #[error("{0} is signed, but the app would refuse it, so nothing was changed: {1}")]
    Check(String, PluginError),
}

/// All of them, so that they can be fixed at once.
#[derive(Debug)]
pub struct Refusals(pub Vec<Refusal>);

impl fmt::Display for Refusals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Nothing was changed.")?;
        self.0.iter().try_for_each(|refusal| write!(f, "\n{refusal}"))
    }
}

/// Why a plugin can't be published.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Refusal {
    #[error(
        "{id} is not the same file as the {version} that is published already. Give it a higher version. \
         Even another version of Rust or a library changes the file."
    )]
    SameVersion { id: String, version: u32 },
    #[error("{id} has the version {version}, but {newest} is published already.")]
    OldVersion { id: String, version: u32, newest: u32 },
    #[error(
        "{id} is published with another key. Everyone who has it would have to install it again."
    )]
    OtherKey { id: String },
    #[error("{id} {version} is in index.json, but its file is missing.")]
    Missing { id: String, version: u32 },
    #[error("There are two plugins with the ID {id}.")]
    Twice { id: String },
}

/// What to publish, and where.
pub struct Options<'a> {
    /// A checkout of the repo.
    pub folder: &'a Path,
    pub plugins: &'a [PathBuf],
    pub key: Key,
    /// What the repo is called.
    pub name: Option<String>,
}

/// What to prepare for a key that is somewhere else, and where.
pub struct PrepareOptions<'a> {
    /// A checkout of the repo. Nothing changes in it.
    pub folder: &'a Path,
    pub plugins: &'a [PathBuf],
    /// The public key, as minisign prints it.
    pub key: &'a str,
    /// Gets the new plugins, not signed yet, and the index that lists them.
    pub out: &'a Path,
}

/// The names of the files.
#[derive(Debug, Default)]
pub struct Published {
    pub new: Vec<String>,
    /// They were there already.
    pub unchanged: Vec<String>,
    /// Other files with the same version are published. Only [`prepare`] accepts that.
    pub kept: Vec<String>,
    /// The repo has a new name.
    pub renamed: bool,
}

/// A plugin that someone wants to publish.
struct Candidate {
    id: String,
    name: String,
    version: u32,
    /// `ID-VERSION.wasm`.
    file: String,
    wasm: Vec<u8>,
}

/// Signs plugins, puts them into the folder and lists them in its index. If anything is wrong with one
/// of them, nothing changes.
pub async fn publish(options: Options<'_>) -> Result<Published, PublishError> {
    let Options { folder, plugins, key, name } = options;
    let (mut index, renamed) = read_index(folder, name)?;
    let runtime = Runtime::new().map_err(|error| PublishError::Runtime(error.to_string()))?;
    let (new, mut published) =
        select(&runtime, folder, &index, plugins, &key.public, Changed::Refuse).await?;
    published.renamed = renamed;

    // Everything is signed and checked somewhere else first, so that stopping at the password leaves
    // nothing behind in the repo.
    let mut signed = vec![];
    if !new.is_empty() {
        let staging = tempfile::tempdir()
            .map_err(|error| PublishError::Write(std::env::temp_dir(), error))?;
        let files: Vec<PathBuf> =
            new.iter().map(|plugin| staging.path().join(&plugin.file)).collect();
        for (plugin, file) in new.iter().zip(&files) {
            write(file, &plugin.wasm)?;
        }
        signed = key.sign(&files)?;
    }
    for (plugin, signature) in new.iter().zip(&signed) {
        let Candidate { id, version, wasm, file, .. } = plugin;
        let offline = Arc::new(Offline);
        runtime
            .load_signed(wasm.clone(), signature, &key.public, id, *version, offline)
            .await
            .map_err(|error| PublishError::Check(file.clone(), error))?;
        add(&mut index, plugin, &key.public);
    }
    if renamed || !new.is_empty() {
        let text = index_text(&index)?;
        for (plugin, signature) in new.iter().zip(&signed) {
            write(&folder.join(&plugin.file), &plugin.wasm)?;
            write(&folder.join(format!("{}.minisig", plugin.file)), signature.as_bytes())?;
        }
        // Last, so that it never lists something that isn't there.
        write(&folder.join(INDEX_FILE), text.as_bytes())?;
    }
    published.new = new.into_iter().map(|plugin| plugin.file).collect();
    Ok(published)
}

/// Finds out what is new, for a key that is somewhere else. Nobody is there to leave plugins out, so one
/// whose file changed without a new version doesn't stop the others.
pub async fn prepare(options: PrepareOptions<'_>) -> Result<Published, PublishError> {
    let PrepareOptions { folder, plugins, key, out } = options;
    let (mut index, _) = read_index(folder, None)?;
    let runtime = Runtime::new().map_err(|error| PublishError::Runtime(error.to_string()))?;
    let (new, mut published) =
        select(&runtime, folder, &index, plugins, key, Changed::Keep).await?;
    if !new.is_empty() {
        std::fs::create_dir_all(out).map_err(|error| PublishError::Write(out.into(), error))?;
        for plugin in &new {
            add(&mut index, plugin, key);
            write(&out.join(&plugin.file), &plugin.wasm)?;
        }
        write(&out.join(INDEX_FILE), index_text(&index)?.as_bytes())?;
    }
    published.new = new.into_iter().map(|plugin| plugin.file).collect();
    Ok(published)
}

/// What to do if a plugin's file changed, but its version didn't.
#[derive(Clone, Copy, PartialEq)]
enum Changed {
    Refuse,
    /// Keep the published one, as long as it has the same plugin interface.
    Keep,
}

/// The plugins that still have to be published. `key` is the public one.
async fn select(
    runtime: &Runtime,
    folder: &Path,
    index: &Index,
    plugins: &[PathBuf],
    key: &str,
    changed: Changed,
) -> Result<(Vec<Candidate>, Published), PublishError> {
    let mut published = Published::default();
    let mut new: Vec<Candidate> = vec![];
    let mut refusals = vec![];
    let mut ids: Vec<String> = vec![];
    for path in plugins {
        let candidate = load(runtime, path).await?;
        let file = &candidate.file;
        let present = match std::fs::read(folder.join(file)) {
            Ok(wasm) => Some(wasm),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(PublishError::Read(folder.join(file), error)),
        };
        if ids.contains(&candidate.id) {
            refusals.push(Refusal::Twice { id: candidate.id });
            continue;
        }
        ids.push(candidate.id.clone());
        match is_new(index, &candidate, key, present.as_deref()) {
            Ok(true) => new.push(candidate),
            Ok(false) => published.unchanged.push(candidate.file),
            Err(Refusal::SameVersion { .. })
                if changed == Changed::Keep && has_our_interface(index, &candidate) =>
            {
                published.kept.push(candidate.file);
            }
            Err(refusal) => refusals.push(refusal),
        }
    }
    if !refusals.is_empty() {
        return Err(PublishError::Refused(Refusals(refusals)));
    }
    Ok((new, published))
}

/// Checks that the app can read it.
fn index_text(index: &Index) -> Result<String, PublishError> {
    let text = serde_json::to_string_pretty(index)? + "\n";
    Index::parse(text.as_bytes()).map_err(PublishError::Index)?;
    Ok(text)
}

fn write(path: &Path, content: &[u8]) -> Result<(), PublishError> {
    std::fs::write(path, content).map_err(|error| PublishError::Write(path.into(), error))
}

/// Also says whether `name` changed something.
fn read_index(folder: &Path, name: Option<String>) -> Result<(Index, bool), PublishError> {
    let path = folder.join(INDEX_FILE);
    let mut index = match std::fs::read(&path) {
        Ok(text) => Index::parse(&text).map_err(PublishError::Index)?,
        // A folder that isn't there is more likely a typing mistake than a new repo.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && folder.is_dir() => {
            let name = name.ok_or_else(|| PublishError::NoName(folder.into()))?;
            return Ok((Index { format: INDEX_FORMAT, name, plugins: vec![] }, true));
        }
        Err(error) => return Err(PublishError::Read(path, error)),
    };
    let renamed = name.filter(|name| *name != index.name);
    let is_renamed = renamed.is_some();
    index.name = renamed.unwrap_or(index.name);
    Ok((index, is_renamed))
}

/// Asks a plugin what it is.
async fn load(runtime: &Runtime, path: &Path) -> Result<Candidate, PublishError> {
    let wasm = std::fs::read(path).map_err(|error| PublishError::Read(path.into(), error))?;
    if wasm.len() > MAX_PLUGIN {
        return Err(PublishError::TooLarge(path.into()));
    }
    let plugin = runtime
        .load(wasm.clone(), Arc::new(Offline))
        .await
        .map_err(|error| PublishError::Load(path.into(), error))?;
    let info = plugin.info();
    let (id, version) = (info.id.clone(), info.version);
    let file = file_name(&id, version).ok_or_else(|| PublishError::Id(path.into(), id.clone()))?;
    Ok(Candidate { id, name: info.name.clone(), version, file, wasm })
}

/// Whether a plugin still has to be published. `present` is what the repo has under its file name.
fn is_new(
    index: &Index,
    plugin: &Candidate,
    key: &str,
    present: Option<&[u8]>,
) -> Result<bool, Refusal> {
    let (id, version) = (plugin.id.clone(), plugin.version);
    let listed = index.plugins.iter().find(|listed| listed.id == id);
    if listed.is_some_and(|listed| listed.key != key) {
        return Err(Refusal::OtherKey { id });
    }
    let releases = listed.map_or(&[][..], |listed| &listed.releases);
    let is_listed = releases.iter().any(|release| release.version == version);
    match present {
        // It may have been pushed, even if the index doesn't have it.
        Some(present) if present != plugin.wasm => {
            return Err(Refusal::SameVersion { id, version });
        }
        None if is_listed => return Err(Refusal::Missing { id, version }),
        _ if is_listed => return Ok(false),
        _ => {}
    }
    match releases.iter().map(|release| release.version).max() {
        Some(newest) if newest > version => Err(Refusal::OldVersion { id, version, newest }),
        _ => Ok(true),
    }
}

/// Whether the published version of this plugin is for this version of the app. Otherwise the new
/// interface needs a new version, or nobody gets it.
fn has_our_interface(index: &Index, plugin: &Candidate) -> bool {
    let listed = index.plugins.iter().filter(|listed| listed.id == plugin.id);
    let mut releases = listed.flat_map(|listed| &listed.releases);
    releases.any(|release| release.version == plugin.version && release.api == API)
}

/// Lists a new version.
fn add(index: &mut Index, plugin: &Candidate, key: &str) {
    // It was just loaded, so it has the interface of this version of the core.
    let release = Release { version: plugin.version, api: API.into() };
    let name = plugin.name.clone();
    match index.plugins.iter_mut().find(|listed| listed.id == plugin.id) {
        Some(listed) => {
            listed.name = name;
            listed.releases.push(release);
        }
        None => index.plugins.push(IndexPlugin {
            id: plugin.id.clone(),
            name,
            key: key.into(),
            releases: vec![release],
        }),
    }
}

/// Plugins have to say what they are without network.
struct Offline;

impl Fetch for Offline {
    fn fetch(
        &self,
        _: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async { Err(RequestError::Network("there is no network here".into())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(version: u32, wasm: &[u8]) -> Candidate {
        let file = file_name("test", version).unwrap();
        Candidate { id: "test".into(), name: "Test".into(), version, file, wasm: wasm.into() }
    }

    fn empty() -> Index {
        Index { format: INDEX_FORMAT, name: "A test".into(), plugins: vec![] }
    }

    fn index() -> Index {
        let mut index = empty();
        add(&mut index, &candidate(2, b"two"), "key");
        add(&mut index, &candidate(4, b"four"), "key");
        index
    }

    #[test]
    fn a_higher_version_is_new() {
        assert_eq!(is_new(&index(), &candidate(5, b"five"), "key", None), Ok(true));
        assert_eq!(is_new(&empty(), &candidate(1, b"one"), "key", None), Ok(true));
        // Signed before, but the index was not written.
        assert_eq!(is_new(&index(), &candidate(5, b"five"), "key", Some(b"five")), Ok(true));
    }

    #[test]
    fn a_published_version_stays_as_it_is() {
        assert_eq!(is_new(&index(), &candidate(4, b"four"), "key", Some(b"four")), Ok(false));
        assert_eq!(is_new(&index(), &candidate(2, b"two"), "key", Some(b"two")), Ok(false));
        let changed = is_new(&index(), &candidate(4, b"other"), "key", Some(b"four"));
        assert_eq!(changed, Err(Refusal::SameVersion { id: "test".into(), version: 4 }));
        // Also if only the index forgot about it.
        let changed = is_new(&empty(), &candidate(4, b"other"), "key", Some(b"four"));
        assert_eq!(changed, Err(Refusal::SameVersion { id: "test".into(), version: 4 }));
        let missing = is_new(&index(), &candidate(4, b"four"), "key", None);
        assert_eq!(missing, Err(Refusal::Missing { id: "test".into(), version: 4 }));
    }

    #[test]
    fn a_new_interface_needs_a_new_version() {
        let mut index = index();
        assert!(has_our_interface(&index, &candidate(4, b"other")));
        assert!(!has_our_interface(&index, &candidate(5, b"five")));
        index.plugins[0].releases[1].api = "0.0".into();
        assert!(!has_our_interface(&index, &candidate(4, b"other")));
    }

    #[test]
    fn versions_only_go_up() {
        let old = is_new(&index(), &candidate(3, b"three"), "key", None);
        assert_eq!(old, Err(Refusal::OldVersion { id: "test".into(), version: 3, newest: 4 }));
    }

    #[test]
    fn a_plugin_keeps_its_key() {
        let other = is_new(&index(), &candidate(5, b"five"), "other key", None);
        assert_eq!(other, Err(Refusal::OtherKey { id: "test".into() }));
    }
}
