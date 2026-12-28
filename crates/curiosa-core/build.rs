//! Makes Rust functions from the Fluent files in `i18n`.

use std::path::Path;
use std::process::ExitCode;

use fluent_typed::{BuildOptions, FtlOutputOptions, LintLevel, build_from_locales_folder};

fn main() -> ExitCode {
    let out = std::env::var("OUT_DIR").expect("Cargo sets this");
    let file = |name| Path::new(&out).join(name).display().to_string();
    build_from_locales_folder(
        BuildOptions::default()
            .with_locales_folder("i18n")
            .with_default_language("en-US")
            .with_output_file_path(&file("l10n.rs"))
            .with_ftl_output(FtlOutputOptions::single_file(&file("l10n.ftl")))
            .with_prefix("")
            .with_lint_level(LintLevel::Strict)
            // The marks for text in both directions. They are only needed once there is a language
            // that is written from right to left.
            .without_bidi_isolation()
            // It would need `rustfmt` for every build.
            .without_format(),
    )
}
