//! What the app measures on a phone also has to work here.

#[path = "../../curiosa-core/tests/common/mod.rs"]
mod common;

use std::path::Path;

use curiosa_android::measure::{Measured, PluginFiles, Way, measure_errors, measure_plugins};

const WAYS: [Way; 3] = [Way::Compiled, Way::WithoutSignals, Way::Interpreted];

fn plugins() -> Vec<PluginFiles> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let files = |name: &str| {
        let files = std::fs::read_dir(folder.join(name).join("tests")).unwrap();
        let read = |file: std::io::Result<std::fs::DirEntry>| {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            (name, std::fs::read_to_string(file.path()).unwrap())
        };
        PluginFiles {
            name: name.into(),
            wasm: common::build(&format!("plugin-{name}"), name),
            pages: files.map(read).collect(),
        }
    };
    ["lewdex", "pornhub", "xhamster"].map(files).into()
}

fn check(results: &[Measured]) {
    for result in results {
        assert_eq!(result.problem, None, "{results:#?}");
    }
}

#[test]
fn every_way_runs_every_plugin() {
    for way in WAYS {
        let results = measure_plugins(way, None, plugins()).unwrap();
        assert_eq!(results.len(), 12);
        check(&results);
    }
}

#[test]
fn every_way_survives_errors() {
    let wasm = common::build("test-plugin", "test-plugin");
    for way in WAYS {
        let results = measure_errors(way, wasm.clone()).unwrap();
        assert_eq!(results.len(), 3);
        check(&results);
    }
}

#[test]
fn keeps_compiled_plugins() {
    let folder = tempfile::tempdir().unwrap();
    let cache = || Some(folder.path().to_str().unwrap().to_owned());
    check(&measure_plugins(Way::Compiled, cache(), plugins()).unwrap());
    assert!(folder.path().read_dir().unwrap().next().is_some());
    check(&measure_plugins(Way::Compiled, cache(), plugins()).unwrap());
}
