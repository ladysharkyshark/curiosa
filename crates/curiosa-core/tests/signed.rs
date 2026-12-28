//! What is refused when a plugin comes from a repo.

mod common;

use std::io::Cursor;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};

use curiosa_core::types::RequestError;
use curiosa_core::{Fetch, LoadError, PluginError, Request, Response, Runtime, words};
use minisign::{KeyAlgorithm, KeyPair};

struct NoNetwork;

impl Fetch for NoNetwork {
    fn fetch(
        &self,
        _: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        Box::pin(async { Err(RequestError::Network("none".into())) })
    }
}

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());
static WASM: LazyLock<Vec<u8>> = LazyLock::new(|| common::build("test-plugin", "test-plugin"));

fn key(kind: KeyAlgorithm) -> KeyPair {
    KeyPair::generate_unencrypted_keypair(kind).unwrap()
}

fn sign(key: &KeyPair, wasm: &[u8]) -> String {
    minisign::sign(None, &key.sk, Cursor::new(wasm), None, None).unwrap().into_string()
}

async fn load(
    wasm: &[u8],
    signature: &str,
    key: &KeyPair,
    id: &str,
    version: u32,
) -> Result<(), PluginError> {
    let (key, fetch) = (key.pk.to_base64(), Arc::new(NoNetwork));
    let plugin = RUNTIME.load_signed(wasm.into(), signature, &key, id, version, fetch).await?;
    assert_eq!((plugin.info().id.as_str(), plugin.info().version), (id, version));
    Ok(())
}

#[tokio::test]
async fn loads_what_the_author_signed() {
    for kind in [KeyAlgorithm::Ed25519, KeyAlgorithm::SlhDsa] {
        let key = key(kind);
        load(&WASM, &sign(&key, &WASM), &key, "test", 1).await.unwrap();
    }
}

#[tokio::test]
async fn refuses_changed_files_and_other_keys() {
    let (first, second) = (key(KeyAlgorithm::Ed25519), key(KeyAlgorithm::Ed25519));
    let signature = sign(&first, &WASM);
    let mut changed = WASM.clone();
    *changed.last_mut().unwrap() ^= 1;
    let error = load(&changed, &signature, &first, "test", 1).await.unwrap_err();
    assert!(matches!(error, PluginError::Changed));
    for other in [second, key(KeyAlgorithm::SlhDsa)] {
        let error = load(&WASM, &sign(&other, &WASM), &first, "test", 1).await.unwrap_err();
        assert!(matches!(error, PluginError::OtherKey), "{error}");
    }
    let error = load(&WASM, "nonsense", &first, "test", 1).await.unwrap_err();
    assert!(matches!(error, PluginError::Signature));
    let result =
        RUNTIME.load_signed(WASM.clone(), &signature, "RW", "test", 1, Arc::new(NoNetwork));
    assert!(matches!(result.await, Err(PluginError::Key)));
}

#[tokio::test]
async fn checks_the_signature_first() {
    let key = key(KeyAlgorithm::Ed25519);
    // This isn't a plugin, which only someone who loads it can notice.
    let error = load(b"nonsense", &sign(&key, &WASM), &key, "test", 1).await.unwrap_err();
    assert!(matches!(error, PluginError::Changed));
    let error = load(b"nonsense", &sign(&key, b"nonsense"), &key, "test", 1).await.unwrap_err();
    assert!(matches!(error, PluginError::Load(LoadError::Incompatible(_))));
}

#[tokio::test]
async fn refuses_another_plugin_than_the_index_names() {
    let key = key(KeyAlgorithm::Ed25519);
    let signature = sign(&key, &WASM);
    for (id, version) in [("other", 1), ("test", 2), ("../test", 1)] {
        let error = load(&WASM, &signature, &key, id, version).await.unwrap_err();
        assert!(matches!(error, PluginError::Mismatch { ref id, version: 1 } if id == "test"));
    }
}

#[tokio::test]
async fn refuses_plugins_for_another_interface() {
    let key = key(KeyAlgorithm::Ed25519);
    // The names of the interface are in the file as plain text.
    let (now, before) = (b"@0.4.0", b"@0.3.0");
    let mut old = WASM.clone();
    let places: Vec<_> =
        (0..old.len() - now.len()).filter(|at| old[*at..].starts_with(now)).collect();
    assert!(!places.is_empty());
    places.iter().for_each(|at| old[*at..][..now.len()].copy_from_slice(before));
    let error = load(&old, &sign(&key, &old), &key, "test", 1).await.unwrap_err();
    assert!(matches!(error, PluginError::Load(LoadError::Incompatible(_))), "{error}");
    let words = words::plugin_error("Test", &error);
    assert_eq!(words, "The plugin for Test is for another version of Curiosa.");
}
