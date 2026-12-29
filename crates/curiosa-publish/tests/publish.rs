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

    /// Prepares new plugins, as GitHub does without the key.
    fn prepare(&self, key: &str) -> Result<String, String> {
        let public = std::fs::read_to_string(self.path(&format!("{key}.pub"))).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_curiosa-publish"));
        command
            .arg("--unsigned")
            .arg(self.path("unsigned"))
            .args(["--public-key", public.lines().nth(1).unwrap()])
            .args([self.path("repo"), self.path("test.wasm")]);
        run(command)
    }

    /// Signs them with the script that has the key on GitHub. `public` is the key that it expects.
    fn sign(&self, key: &str, public: &str) -> Result<String, String> {
        let public = std::fs::read_to_string(self.path(&format!("{public}.pub"))).unwrap();
        let mut command = Command::new("bash");
        command
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/sign-plugins.sh"))
            .args([self.path("unsigned"), self.path("repo")])
            .env("PLUGIN_KEY", std::fs::read_to_string(self.path(&format!("{key}.key"))).unwrap())
            .env("PLUGIN_PUBLIC_KEY", public.lines().nth(1).unwrap());
        run(command)
    }

    /// What it said, or the error.
    fn publish(&self, key: &str, options: &[&str]) -> Result<String, String> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_curiosa-publish"));
        command
            .arg("--key")
            .arg(self.path(&format!("{key}.key")))
            .args(options)
            .args([self.path("repo"), self.path("test.wasm")]);
        run(command)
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

/// What it said, or the error.
fn run(mut command: Command) -> Result<String, String> {
    let output = command.stdin(Stdio::null()).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    if output.status.success() { Ok(text(output.stdout)) } else { Err(text(output.stderr)) }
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

/// Both kinds of keys, because minisign names their signatures differently.
#[tokio::test]
async fn signs_somewhere_else_what_was_prepared() {
    for options in [&[][..], &["-E"]] {
        let place = Place::new();
        place.key("mine", options);
        std::fs::write(
            place.path("repo/index.json"),
            r#"{ "format": 1, "name": "A test", "plugins": [] }"#,
        )
        .unwrap();
        let before = place.files();

        assert!(place.prepare("mine").unwrap().contains("is new"));
        assert_eq!(place.files(), before);
        place.sign("mine", "mine").unwrap();

        // The app takes it.
        let index = place.index();
        let plugin = &index["plugins"][0];
        let version = plugin["releases"][0]["version"].as_u64().unwrap() as u32;
        let files = place.files();
        let file = format!("test-{version}.wasm");
        let signature = std::str::from_utf8(&files[&format!("{file}.minisig")]).unwrap();
        assert_eq!(files.len(), 3);
        curiosa_core::Runtime::new()
            .unwrap()
            .load_signed(
                files[&file].clone(),
                signature,
                plugin["key"].as_str().unwrap(),
                "test",
                version,
                std::sync::Arc::new(NoNetwork),
            )
            .await
            .unwrap();

        // Changed without a new version. The published one stays, and nothing is left to sign.
        std::fs::remove_dir_all(place.path("unsigned")).unwrap();
        change(&place.path("test.wasm"));
        assert!(place.prepare("mine").unwrap().contains("the published one stays"));
        assert!(!place.path("unsigned").exists());
        assert_eq!(place.files(), files);
    }
}

#[test]
fn signing_somewhere_else_refuses_what_the_app_would_refuse() {
    let place = Place::new();
    place.key("mine", &[]);
    place.key("other", &[]);
    std::fs::create_dir(place.path("unsigned")).unwrap();
    let write = |name: &str, content: &str| std::fs::write(place.path(name), content).unwrap();
    write("unsigned/index.json", "{}");
    write("unsigned/test-1.wasm", "a plugin");

    assert!(place.sign("other", "mine").unwrap_err().contains("another key"));
    assert_eq!(place.files().len(), 0);

    write("repo/test-1.wasm", "another plugin");
    assert!(place.sign("mine", "mine").unwrap_err().contains("published already"));
    assert_eq!(place.files().len(), 1);

    write("unsigned/README.md", "Something else");
    assert!(place.sign("mine", "mine").unwrap_err().contains("README.md"));
    assert_eq!(place.files().len(), 1);
}

struct NoNetwork;

impl curiosa_core::Fetch for NoNetwork {
    fn fetch(
        &self,
        _: curiosa_core::Request,
    ) -> std::pin::Pin<
        Box<
            dyn Future<Output = Result<curiosa_core::Response, curiosa_core::types::RequestError>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async { panic!("plugins say what they are without network") })
    }
}
