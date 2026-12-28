//! Made-up plugins, and repos that have them.

use std::collections::HashMap;
use std::io::Cursor;
use std::pin::Pin;
use std::sync::{LazyLock, Mutex};

use curiosa_core::types::{Header, RequestError};
use curiosa_core::{API, Fetch, INDEX_FORMAT, Index, IndexPlugin, Release, Request, Response};
use minisign::{KeyAlgorithm, KeyPair};
use tokio::sync::Semaphore;

static WASM: LazyLock<Vec<u8>> = LazyLock::new(|| super::build("test-plugin", "test-plugin"));

pub fn key() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

/// The test plugin with another ID and version. `hosts` are one more for the site, and one for media.
pub fn plugin(id: &str, version: u32, hosts: (&str, &str)) -> Vec<u8> {
    let mut wasm = WASM.clone();
    let start = b"about this plugin:";
    let places = wasm.windows(start.len()).enumerate().filter(|(_, bytes)| bytes == start);
    let places: Vec<_> = places.map(|(at, _)| at + start.len()).collect();
    let [at] = places[..] else { panic!("the plugin has {} places", places.len()) };
    let about = format!("{id}|{version}|{}|{}|", hosts.0, hosts.1);
    wasm[at..][..about.len()].copy_from_slice(about.as_bytes());
    wasm
}

pub fn sign(key: &KeyPair, wasm: &[u8]) -> String {
    minisign::sign(None, &key.sk, Cursor::new(wasm), None, None).unwrap().into_string()
}

/// The internet: files by address, and everything that was asked for.
pub struct Net {
    pub files: Mutex<HashMap<String, Vec<u8>>>,
    pub asked: Mutex<Vec<String>>,
    /// Addresses with `slow` in them need one of these to get an answer.
    pub slow: Semaphore,
}

impl Default for Net {
    fn default() -> Self {
        Self { files: Mutex::default(), asked: Mutex::default(), slow: Semaphore::new(0) }
    }
}

impl Fetch for Net {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async move {
            let url = request.url.to_string();
            assert!(request.cookies.header(&request.url).is_empty() && request.headers.is_empty());
            self.asked.lock().unwrap().push(url.clone());
            if url.contains("slow") {
                self.slow.acquire().await.unwrap().forget();
            }
            if url.contains("offline") {
                return Err(RequestError::Network("offline".into()));
            }
            let file = self.files.lock().unwrap().get(&url).cloned();
            let Some(body) = file else {
                return Ok(Response { status: 404, ..Default::default() });
            };
            if let Some(to) = body.strip_prefix(b"to ") {
                let value = String::from_utf8(to.to_vec()).unwrap();
                let headers = vec![Header { name: "Location".into(), value }];
                return Ok(Response { status: 302, headers, ..Default::default() });
            }
            Ok(Response { status: 200, body: body.into(), ..Default::default() })
        })
    }
}

impl Net {
    pub fn put(&self, url: &str, file: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(url.into(), file.into());
    }

    /// What was asked for since the last time.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    /// Adds a plugin to the repo in a folder, or a version to one that it has.
    pub fn publish(
        &self,
        folder: &str,
        key: &KeyPair,
        id: &str,
        version: u32,
        hosts: (&str, &str),
    ) {
        let wasm = plugin(id, version, hosts);
        let file = format!("{folder}{id}-{version}.wasm");
        self.put(&format!("{file}.minisig"), sign(key, &wasm));
        self.put(&file, wasm);
        self.change_index(folder, |index| {
            let key = key.pk.to_base64();
            let release = Release { version, api: API.into() };
            match index.plugins.iter_mut().find(|plugin| plugin.id == id) {
                Some(plugin) => {
                    plugin.key = key;
                    plugin.releases.retain(|release| release.version != version);
                    plugin.releases.push(release);
                }
                None => index.plugins.push(IndexPlugin {
                    id: id.into(),
                    name: id.to_uppercase(),
                    key,
                    releases: vec![release],
                }),
            }
        });
    }

    pub fn change_index(&self, folder: &str, change: impl FnOnce(&mut Index)) {
        let url = format!("{folder}index.json");
        let index = self.files.lock().unwrap().get(&url).map(|json| Index::parse(json).unwrap());
        let empty = || Index { format: INDEX_FORMAT, name: "Test repo".into(), plugins: vec![] };
        let mut index = index.unwrap_or_else(empty);
        change(&mut index);
        self.put(&url, serde_json::to_vec(&index).unwrap());
    }
}
