//! What the first page of a new app says about the sites.

use crate::types::Features;
use crate::{Core, l10n};

/// A site on the first page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WelcomeSite {
    /// The ID of the site.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What it has.
    pub has: String,
}

/// The sites that work without setting anything up, by name.
pub fn welcome_sites(core: &Core) -> Vec<WelcomeSite> {
    let sites = core.sites().into_iter().filter(|site| {
        let info = site.info();
        !info.features.contains(Features::NEEDS_ACCOUNT) && !core.needs_server(&info.id)
    });
    let sites = sites.map(|site| {
        let info = site.info();
        WelcomeSite { id: info.id.clone(), name: info.name.clone(), has: has(info.features) }
    });
    let mut sites: Vec<_> = sites.collect();
    sites.sort_by_key(|site| site.name.to_lowercase());
    sites
}

fn has(features: Features) -> String {
    match (features.contains(Features::SEARCH), features.contains(Features::SHORTS)) {
        (true, true) => l10n().videos_and_shorts(),
        (false, true) => l10n().only_in_shorts(),
        (_, false) => l10n().videos(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_sites_have() {
        assert_eq!(has(Features::SEARCH | Features::SHORTS), "Videos and Shorts");
        assert_eq!(has(Features::SHORTS), "Only in Shorts");
        assert_eq!(has(Features::SEARCH), "Videos");
    }
}
