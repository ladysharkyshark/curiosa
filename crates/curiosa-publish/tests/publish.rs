//! Makes repos with the real `minisign` and keys that are only for this.

#[path = "../../curiosa-core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Place(tempfile::TempDir);

impl Place {
    fn new() -> Self {
        let place = Self(tempfile::tempdir().unwrap());
        std::fs::create_dir(place.path("repo")).unwrap();
        std::fs::write(place.path("test.wasm"), common::build("test-plugin", "test-plugin"))
            .unwrap();
        place
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// Without a password, because nobody is there to type one.
    fn key(&self, name: &str, options: &[&str]) {
        let status = Command::new("minisign")
            .args(["-G", "-W"])
            .args(options)
            .arg("-s")
            .arg(self.path(&format!("{name}.key")))
            .arg("-p")
            .arg(self.path(&format!("{name}.pub")))
            .stdout(Stdio::null())
            .status()
            .expect("minisign should be in the development shell");
        assert!(status.success());
    }

    /// What it said, or the error.
    fn publish(&self, key: &str, options: &[&str]) -> Result<String, String> {
        let output = Command::new(env!("CARGO_BIN_EXE_curiosa-publish"))
            .arg("--key")
            .arg(self.path(&format!("{key}.key")))
            .args(options)
            .args([self.path("repo"), self.path("test.wasm")])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        if output.status.success() { Ok(text(output.stdout)) } else { Err(text(output.stderr)) }
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let files = std::fs::read_dir(self.path("repo")).unwrap().map(|file| {
            let file = file.unwrap();
            (file.file_name().into_string().unwrap(), std::fs::read(file.path()).unwrap())
        });
        files.collect()
    }

    fn index(&self) -> Value {
        serde_json::from_slice(&self.files()["index.json"]).unwrap()
    }
}

/// Another file that is the same plugin.
fn change(path: &Path) {
    let mut wasm = std::fs::read(path).unwrap();
    // A section that WebAssembly ignores: its kind, its length, and its name with the length.
    wasm.extend([0, 2, 1, b'x']);
    std::fs::write(path, wasm).unwrap();
}

#[test]
fn makes_a_repo_and_never_changes_what_is_published() {
    let place = Place::new();
    place.key("mine", &[]);

    assert!(place.publish("mine", &[]).unwrap_err().contains("--name"));
    assert_eq!(place.files().len(), 0);

    place.publish("mine", &["--name", "A test"]).unwrap();
    let first = place.files();
    let index = place.index();
    let version = index["plugins"][0]["releases"][0]["version"].as_u64().unwrap();
    let file = format!("test-{version}.wasm");
    let names: Vec<_> = first.keys().cloned().collect();
    assert_eq!(names, ["index.json".into(), file.clone(), format!("{file}.minisig")]);
    assert_eq!(index["name"], "A test");
    let key = std::fs::read_to_string(place.path("mine.pub")).unwrap();
    assert_eq!(index["plugins"][0]["key"], key.lines().nth(1).unwrap());

    // Again. Nothing is signed anew.
    assert!(place.publish("mine", &[]).unwrap().contains("Nothing is new"));
    assert_eq!(place.files(), first);

    // Only the name.
    place.publish("mine", &["--name", "Another name"]).unwrap();
    assert_eq!(place.index()["name"], "Another name");
    let first = place.files();

    change(&place.path("test.wasm"));
    assert!(place.publish("mine", &[]).unwrap_err().contains("higher version"));
    assert_eq!(place.files(), first);
}

#[test]
fn takes_the_older_keys_of_minisign_too() {
    let place = Place::new();
    place.key("old", &["-E"]);
    place.publish("old", &["--name", "A test"]).unwrap();
    assert!(place.index()["plugins"][0]["key"].as_str().unwrap().starts_with("RW"));
}

#[test]
fn a_public_key_that_does_not_fit_changes_nothing() {
    let place = Place::new();
    place.key("mine", &[]);
    place.key("other", &[]);
    std::fs::copy(place.path("other.pub"), place.path("mine.pub")).unwrap();
    assert!(place.publish("mine", &["--name", "A test"]).unwrap_err().contains("would refuse it"));
    assert_eq!(place.files().len(), 0);
}

#[test]
fn says_how_to_make_a_key() {
    let place = Place::new();
    let error = place.publish("none", &["--name", "A test"]).unwrap_err();
    assert!(error.contains("minisign -G"), "{error}");
}
