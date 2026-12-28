//! Words that can be compared. From Lewdex, which is in the public domain.

use icu_casemap::{CaseMapper, CaseMapperBorrowed};
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use icu_properties::props::GeneralCategory;
use icu_properties::{CodePointMapData, CodePointMapDataBorrowed};
use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::{WordSegmenter, WordSegmenterBorrowed};

const CASE: CaseMapperBorrowed<'static> = CaseMapper::new();
const NFD: DecomposingNormalizerBorrowed<'static> = DecomposingNormalizerBorrowed::new_nfd();
const NFC: ComposingNormalizerBorrowed<'static> = ComposingNormalizerBorrowed::new_nfc();
const CATEGORY: CodePointMapDataBorrowed<'static, GeneralCategory> =
    CodePointMapData::<GeneralCategory>::new();
const WORDS: WordSegmenterBorrowed<'static> =
    WordSegmenter::new_for_non_complex_scripts(WordBreakInvariantOptions::default());

/// Without upper case and accents, so that the same word is written in one way.
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let folded = CASE.fold_string(text);
    let without_accents: String = NFD
        .normalize(&folded)
        .chars()
        .filter(|c| CATEGORY.get(*c) != GeneralCategory::NonspacingMark)
        .collect();
    NFC.normalize(&without_accents).into_owned()
}

/// The words of a text, folded. Numbers count, but not signs. Sites write some words with a dash in one
/// place and with a space in another, so a dash separates them.
pub fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for part in text.split(['.', '_', '-', ':']) {
        let mut breaks = WORDS.segment_str(part);
        let mut start = breaks.next().unwrap_or(0);
        while let Some(end) = breaks.next() {
            if breaks.is_word_like() {
                words.push(fold(&part[start..end]));
            }
            start = end;
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_look_the_same() {
        assert_eq!(words("Café-Visit, IN the_Garden!"), ["cafe", "visit", "in", "the", "garden"]);
        assert_eq!(words("Straße 2.0"), ["strasse", "2", "0"]);
        assert!(words(" … ").is_empty());
    }
}
