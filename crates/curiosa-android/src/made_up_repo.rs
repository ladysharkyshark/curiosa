//! A repo that doesn't exist, with one plugin, so that a test can install something.

use std::io::Cursor;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use curiosa_core::types::RequestError;
use curiosa_core::{API, Fetch, INDEX_FORMAT, Request, Response};
use minisign::{KeyPair, PError};

/// Where it is. Everything else on the internet is missing.
const ADDRESS: &str = "https://repo.test/";

struct Repo {
    index: String,
    plugin: Vec<u8>,
    signature: String,
}

/// Without the repo, everything is missing.
struct Internet(Option<Repo>);

/// The internet with only this repo. Its plugin is the test plugin from the folder with those of the app.
pub fn internet(plugins: &Path) -> Arc<dyn Fetch> {
    let repo = std::fs::read(plugins.join("test_plugin.wasm")).map_err(PError::from).and_then(repo);
    if let Err(error) = &repo {
        log::error!("there is no made-up repo: {error}");
    }
    Arc::new(Internet(repo.ok()))
}

fn repo(mut plugin: Vec<u8>) -> Result<Repo, PError> {
    // Its ID and version have a place that can be changed, because the app has the original one.
    let start = b"about this plugin:";
    if let Some(at) = plugin.windows(start.len()).position(|bytes| bytes == start) {
        let about = b"extra|1|||";
        plugin[at + start.len()..][..about.len()].copy_from_slice(about);
    }
    let KeyPair { pk, sk } =
        KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)?;
    let signature = minisign::sign(None, &sk, Cursor::new(&plugin), None, None)?.into_string();
    let key = pk.to_base64();
    let release = format!(r#"{{"version":1,"api":"{API}"}}"#);
    let offer = format!(r#"{{"id":"extra","name":"Extra","key":"{key}","releases":[{release}]}}"#);
    let index = format!(r#"{{"format":{INDEX_FORMAT},"name":"Made up","plugins":[{offer}]}}"#);
    Ok(Repo { index, plugin, signature })
}

impl Fetch for Internet {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        let file = self.0.as_ref().zip(request.url.as_str().strip_prefix(ADDRESS));
        let body = file.and_then(|(repo, file)| match file {
            "index.json" => Some(repo.index.clone().into_bytes()),
            "extra-1.wasm" => Some(repo.plugin.clone()),
            "extra-1.wasm.minisig" => Some(repo.signature.clone().into_bytes()),
            _ => None,
        });
        let status = if body.is_some() { 200 } else { 404 };
        let body = body.unwrap_or_default().into();
        Box::pin(async move { Ok(Response { status, body, ..Response::default() }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_can_be_read() {
        let repo = repo(b"about this plugin:test|1|||....".to_vec()).unwrap();
        let index = curiosa_core::Index::parse(repo.index.as_bytes()).unwrap();
        assert_eq!(index.plugins[0].id, "extra");
        assert!(repo.plugin.starts_with(b"about this plugin:extra|1|||"));
    }
}
