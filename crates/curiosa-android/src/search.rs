//! What someone searches for, and the choices below it.

use curiosa_core::search::{ages, all_sites, heights, lengths, sorts};
use curiosa_core::{Search, l10n};

use crate::core::Core;

/// Words and choices. Kotlin keeps this, and gets another one with every [`Choice`].
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SearchFor {
    /// The words.
    pub words: String,
    /// These are places in the lists of the core.
    #[uniffi(default = 0)]
    pub sort: u8,
    /// How long the videos are.
    #[uniffi(default = 0)]
    pub length: u8,
    /// When they were uploaded.
    #[uniffi(default = 0)]
    pub uploaded: u8,
    /// How good the picture is.
    #[uniffi(default = 0)]
    pub quality: u8,
    /// The ID of the only site to search.
    #[uniffi(default = None)]
    pub site: Option<String>,
}

/// Something to choose for a search.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Filter {
    /// Such as `Length`.
    pub name: String,
    /// The first one is as if nobody chose anything.
    pub choices: Vec<Choice>,
    /// Which one it is now.
    pub chosen: u32,
}

/// One of the choices of a [`Filter`].
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Choice {
    /// Such as `10 to 40 minutes`.
    pub name: String,
    /// The search with this choice.
    pub search: SearchFor,
}

/// The value at a place, or the first one if there is no such place.
fn at<T: Copy, const N: usize>(choices: [(T, String); N], place: u8) -> T {
    choices.get(usize::from(place)).unwrap_or(&choices[0]).0
}

impl SearchFor {
    /// For the core. The site is separate.
    pub fn search(&self) -> Search {
        let (min_duration, max_duration) = at(lengths(), self.length);
        Search {
            words: self.words.clone(),
            sort: (self.sort != 0).then_some(at(sorts(), self.sort)),
            min_duration,
            max_duration,
            uploaded_within: at(ages(), self.uploaded),
            min_height: at(heights(), self.quality),
        }
    }

    fn filter<T, const N: usize>(
        &self,
        name: String,
        choices: [(T, String); N],
        chosen: u8,
        with: impl Fn(Self, u8) -> Self,
    ) -> Filter {
        let choices = choices.into_iter().zip(0..).map(|((_, name), place)| {
            let search = with(self.clone(), place);
            Choice { name, search }
        });
        Filter { name, choices: choices.collect(), chosen: chosen.into() }
    }
}

#[uniffi::export]
impl Core {
    /// Everything that someone can choose for a search.
    pub fn filters(&self, search: SearchFor) -> Vec<Filter> {
        let off = self.core.library().settings().sites_off;
        let sites = self.core.sites();
        let sites = sites.iter().map(|site| site.info()).filter(|info| !off.contains(&info.id));
        let mut sites: Vec<_> =
            sites.map(|info| (Some(info.id.clone()), info.name.clone())).collect();
        sites.sort_by(|a, b| a.1.cmp(&b.1));
        sites.insert(0, (None, all_sites(sites.len())));
        let chosen = sites.iter().position(|(site, _)| *site == search.site).unwrap_or(0);
        let choices = sites.into_iter().map(|(site, name)| {
            let search = SearchFor { site, ..search.clone() };
            Choice { name, search }
        });
        let sites =
            Filter { name: l10n().sites(), choices: choices.collect(), chosen: chosen as u32 };
        vec![
            search
                .filter(l10n().sort_by(), sorts(), search.sort, |s, sort| SearchFor { sort, ..s }),
            search.filter(l10n().filter_length(), lengths(), search.length, |s, length| {
                SearchFor { length, ..s }
            }),
            search.filter(l10n().filter_uploaded(), ages(), search.uploaded, |s, uploaded| {
                SearchFor { uploaded, ..s }
            }),
            search.filter(l10n().quality(), heights(), search.quality, |s, quality| SearchFor {
                quality,
                ..s
            }),
            sites,
        ]
    }
}

#[cfg(test)]
mod tests {
    use curiosa_core::types::Sort;

    use super::*;
    use crate::made_up;

    #[test]
    fn every_choice_has_its_search() {
        let core = made_up::core();
        let filters = core.filters(SearchFor { words: "a".into(), ..SearchFor::default() });
        let names: Vec<_> = filters.iter().map(|filter| filter.name.as_str()).collect();
        assert_eq!(names, ["Sort by", "Length", "Uploaded", "Quality", "Sites"]);
        assert!(filters.iter().all(|filter| filter.chosen == 0));

        let newest = filters[0].choices[1].search.clone();
        assert_eq!(newest.search().sort, Some(Sort::Newest));
        let long = core.filters(newest)[1].choices[3].search.clone();
        assert_eq!(long.search().min_duration, Some(2400));
        assert_eq!(long.search().sort, Some(Sort::Newest), "it keeps what was chosen before");
        let alpha = core.filters(long)[4].choices[1].search.clone();
        assert_eq!(alpha.site.as_deref(), Some("alpha"));
        assert_eq!(core.filters(alpha)[4].chosen, 1);
        assert_eq!(filters[0].choices[0].search.search(), Search::new("a"));
    }
}
