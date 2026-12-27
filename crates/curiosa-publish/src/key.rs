//! Signing with `minisign`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Why nothing could be signed.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error(
        "there is no key at {}. To make one:\n\n  minisign -G -s {} -p {}\n\nKeep a copy of the \
         first file and its password in a safe place. Nobody can replace a lost key.",
        .0.display(), .0.display(), .0.with_extension("pub").display()
    )]
    Missing(PathBuf),
    #[error("could not read the public key {}: {}", .0.display(), .1)]
    Public(PathBuf, std::io::Error),
    #[error("{} is not a public key of minisign", .0.display())]
    NotPublic(PathBuf),
    #[error("could not start minisign: {0}")]
    Start(std::io::Error),
    #[error("minisign didn't sign, so nothing was changed")]
    Refused,
    #[error("could not read what minisign wrote: {0}")]
    Signature(std::io::Error),
}

/// A pair of keys. Only `minisign` reads the secret one.
pub struct Key {
    secret: PathBuf,
    /// As minisign prints it.
    pub public: String,
}

impl Key {
    /// Reads the public key, which is next to the secret one.
    pub fn open(secret: PathBuf) -> Result<Self, KeyError> {
        if !secret.exists() {
            return Err(KeyError::Missing(secret));
        }
        let path = secret.with_extension("pub");
        let public = match std::fs::read_to_string(&path) {
            Ok(public) => public,
            Err(error) => return Err(KeyError::Public(path, error)),
        };
        // The first line is a comment.
        match public.lines().nth(1).map(str::trim) {
            Some(key) if !key.is_empty() => Ok(Self { public: key.into(), secret }),
            _ => Err(KeyError::NotPublic(path)),
        }
    }

    /// Signs files, and returns their signatures. All at once, so that minisign asks for the
    /// password only once.
    pub fn sign(&self, files: &[PathBuf]) -> Result<Vec<String>, KeyError> {
        // It uses the terminal of this program, so the password doesn't pass through here.
        let status = Command::new("minisign")
            .arg("-S")
            .arg("-s")
            .arg(&self.secret)
            .arg("-m")
            .args(files)
            .status()
            .map_err(KeyError::Start)?;
        if !status.success() {
            return Err(KeyError::Refused);
        }
        files.iter().map(|file| signature(file).map_err(KeyError::Signature)).collect()
    }
}

/// Minisign 2 has another ending for its new kind of key.
fn signature(file: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(file.with_added_extension("minisig2"))
        .or_else(|_| std::fs::read_to_string(file.with_added_extension("minisig")))
}
