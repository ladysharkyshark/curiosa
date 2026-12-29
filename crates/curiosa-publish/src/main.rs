//! Puts signed plugins into a folder that is a plugin repo, and lists them in its `index.json`.
//!
//! `minisign` signs, and asks for the key's password itself. This program never gets to see it. It
//! doesn't commit or push either.

mod key;
mod publish;

use std::path::PathBuf;
use std::process::ExitCode;

use curiosa_core::OWN_KEY;
use lexopt::prelude::*;

use crate::key::Key;
use crate::publish::{Options, PrepareOptions, Published};

const HELP: &str = "\
Usage: publish [--key FILE] [--name NAME] FOLDER [PLUGIN.wasm...]
       publish --unsigned OUT [--public-key KEY] FOLDER [PLUGIN.wasm...]

Signs plugins and puts them into FOLDER, the checkout of a plugin repo. Without any plugin, it takes
Curiosa's own.

  --key FILE   The secret key of minisign. The public one has to be next to it and end with .pub.
               Without this: ~/.minisign/curiosa-plugins.key
  --name NAME  What the repo is called. Only needed for a new one, and changes the name otherwise.

With --unsigned, nothing is signed and FOLDER stays as it is. The new plugins and their index.json go
into OUT, for a computer that has the key. Plugins that changed without a new version are left out.

  --public-key KEY  The key that will sign them, as minisign prints it. Without this: Curiosa's own.
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut paths: Vec<PathBuf> = vec![];
    let (mut key, mut name) = (None, None);
    let (mut unsigned, mut public_key) = (None, None);
    let mut args = lexopt::Parser::from_env();
    while let Some(arg) = args.next()? {
        match arg {
            Long("key") => key = Some(PathBuf::from(args.value()?)),
            Long("name") => name = Some(args.value()?.string()?),
            Long("unsigned") => unsigned = Some(PathBuf::from(args.value()?)),
            Long("public-key") => public_key = Some(args.value()?.string()?),
            Value(path) => paths.push(path.into()),
            Short('h') | Long("help") => {
                print!("{HELP}");
                return Ok(());
            }
            other => return Err(other.unexpected().into()),
        }
    }
    if paths.is_empty() {
        return Err(HELP.into());
    }
    let folder = paths.remove(0);
    if paths.is_empty() {
        paths = own_plugins()?;
    }
    if let Some(out) = unsigned {
        if key.is_some() || name.is_some() {
            return Err("--unsigned doesn't sign, and can't change the name".into());
        }
        let key = public_key.as_deref().unwrap_or(OWN_KEY);
        let options = PrepareOptions { folder: &folder, plugins: &paths, key, out: &out };
        print(&publish::prepare(options).await?);
        return Ok(());
    }
    if public_key.is_some() {
        return Err(
            "--public-key is only for --unsigned. Otherwise it is next to the secret one".into()
        );
    }
    let key = match key {
        Some(key) => key,
        None => std::env::home_dir()
            .ok_or("there is no home folder, so say where the key is with --key")?
            .join(".minisign/curiosa-plugins.key"),
    };
    let key = Key::open(key)?;

    let published =
        publish::publish(Options { folder: &folder, plugins: &paths, key, name }).await?;
    print(&published);
    if !published.new.is_empty() || published.renamed {
        println!("Look at the changes in {}, then commit and push them.", folder.display());
    }
    Ok(())
}

fn print(published: &Published) {
    let Published { new, unchanged, kept, renamed } = published;
    for file in unchanged {
        println!("{file} is there already.");
    }
    for file in kept {
        println!("{file} changed, but not its version, so the published one stays.");
    }
    for file in new {
        println!("{file} is new.");
    }
    if *renamed {
        println!("index.json has the repo's new name.");
    }
    if new.is_empty() && !renamed {
        println!("Nothing is new.");
    }
}

/// The plugins of this repository, which the flake builds.
fn own_plugins() -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let folder = std::env::var_os("CURIOSA_PLUGINS")
        .ok_or("which plugins? Name their .wasm files, or start this with `nix run .#publish`")?;
    let mut plugins = vec![];
    for file in std::fs::read_dir(folder)? {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "wasm") {
            plugins.push(path);
        }
    }
    plugins.sort();
    Ok(plugins)
}
