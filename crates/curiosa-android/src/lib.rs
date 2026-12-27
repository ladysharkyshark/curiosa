//! The core for the Android app. UniFFI makes Kotlin functions from what is exported here.
//!
//! So far it only measures how plugins run on a phone, see `docs/android.md`.

// The code that UniFFI generates for this crate. Nothing else here may be unsafe.
#![allow(unsafe_code)]

pub mod measure;
mod saved;

uniffi::setup_scaffolding!();
