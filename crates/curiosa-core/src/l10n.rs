//! The texts of all apps, from the Fluent files in `i18n`.

use std::sync::LazyLock;

mod made {
    #![allow(missing_docs, dead_code, clippy::all, reason = "`build.rs` writes this")]

    include!(concat!(env!("OUT_DIR"), "/l10n.rs"));
}

pub use made::{L10n, L10nLanguage, NewOfSubscriptions};

/// Every text, in the language of this person. There is a function for each message of the Fluent files,
/// so `delete-file.question` is `l10n().delete_file_question()`. Texts that need more than that are in
/// [`words`](crate::words).
pub fn l10n() -> &'static L10nLanguage {
    static TEXTS: LazyLock<L10nLanguage> = LazyLock::new(|| L10n::default().load());
    &TEXTS
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    /// Everything in the Rust files of a folder.
    fn sources(folder: &Path, all: &mut String) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, all);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                *all += &fs::read_to_string(path).unwrap();
            }
        }
    }

    #[test]
    fn every_text_is_used() {
        let mut code = String::new();
        for name in ["curiosa", "curiosa-android", "curiosa-core"] {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name).join("src");
            sources(&folder, &mut code);
        }
        // Without spaces, because calls can be on several lines.
        code.retain(|letter| !letter.is_whitespace());
        let unused = made::MESSAGE_CONTRACTS.iter().filter_map(|contract| {
            let attribute = contract.attribute.map(|name| format!("_{name}")).unwrap_or_default();
            let name = format!("{}{attribute}", contract.message).replace('-', "_");
            (!code.contains(&format!(".{name}("))).then_some(name)
        });
        assert_eq!(unused.collect::<Vec<_>>(), [""; 0]);
    }
}
