use std::path::Path;
use std::process::Command;

/// Compiles a plugin of this workspace, whose library has the name `lib`.
pub fn build(package: &str, lib: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // A folder of its own, because the usual one can be locked.
    let target = root.join("target/plugins");
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--locked", "--lib", "--profile", "plugin"])
        .args(["--target", "wasm32-unknown-unknown", "--package", package, "--target-dir"])
        .arg(&target)
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(status.success(), "could not build {package}");
    let file = lib.replace('-', "_") + ".wasm";
    std::fs::read(target.join("wasm32-unknown-unknown/plugin").join(file)).unwrap()
}
