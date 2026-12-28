//! What someone can search for, and choose below the search field.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::l10n;
use crate::types::{Features, Info, Query, Sort, Timestamp, VideoItem};

/// What someone searches for, on all sites.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    /// The words.
    pub words: String,
    /// `None` leaves it to the sites, like [`Sort::Relevance`].
    pub sort: Option<Sort>,
    /// At least this long, in seconds.
    pub min_duration: Option<u32>,
    /// At most this long, in seconds.
    pub max_duration: Option<u32>,
    /// Uploaded in the last days, weeks and so on. Sites only know it roughly.
    pub uploaded_within: Option<Duration>,
    /// At least this quality, such as 1080.
    pub min_height: Option<u32>,
}

const DAY: u64 = 24 * 60 * 60;

/// Every order that someone can choose, with its name.
pub fn sorts() -> [(Sort, String); 5] {
    [
        (Sort::Relevance, l10n().sort_by_relevance()),
        (Sort::Newest, l10n().sort_by_newest()),
        (Sort::MostViewed, l10n().sort_by_most_viewed()),
        (Sort::TopRated, l10n().sort_by_top_rated()),
        (Sort::Longest, l10n().sort_by_longest()),
    ]
}

/// `min_duration` and `max_duration`.
pub type Lengths = (Option<u32>, Option<u32>);

/// What someone can choose for [`Lengths`].
pub fn lengths() -> [(Lengths, String); 4] {
    [
        ((None, None), l10n().filter_length_any()),
        ((None, Some(10 * 60)), l10n().filter_length_short()),
        ((Some(10 * 60), Some(40 * 60)), l10n().filter_length_medium()),
        ((Some(40 * 60), None), l10n().filter_length_long()),
    ]
}

/// What someone can choose for `uploaded_within`.
pub fn ages() -> [(Option<Duration>, String); 5] {
    let days = |days| Some(Duration::from_secs(days * DAY));
    [
        (None, l10n().filter_uploaded_any()),
        (days(1), l10n().filter_uploaded_day()),
        (days(7), l10n().filter_uploaded_week()),
        (days(30), l10n().filter_uploaded_month()),
        (days(365), l10n().filter_uploaded_year()),
    ]
}

/// What someone can choose for `min_height`.
pub fn heights() -> [(Option<u32>, String); 4] {
    [None, Some(720), Some(1080), Some(2160)].map(|height| {
        let name = height
            .map_or_else(|| l10n().filter_quality_any(), |height| l10n().filter_quality(height));
        (height, name)
    })
}

/// For searching all of this many sites.
pub fn all_sites(count: usize) -> String {
    if count == 2 { l10n().all_of_two() } else { l10n().all_of_more() }
}

/// A part of a [`Search`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Criterion {
    /// The order of the results.
    Sort,
    /// How long they are.
    Duration,
    /// When they were uploaded.
    Uploaded,
    /// How good the picture is.
    Height,
}

impl Search {
    /// Only words.
    pub fn new(words: impl Into<String>) -> Self {
        Self { words: words.into(), ..Self::default() }
    }

    /// What a site cannot do for this search, so that an app can say it. Its results can then have
    /// videos that someone did not ask for, or another order.
    pub fn missing(&self, site: &Info) -> Vec<Criterion> {
        let has = |feature| site.features.contains(feature);
        let sort =
            self.sort.is_none_or(|sort| sort == Sort::Relevance || site.sorts.contains(&sort));
        let duration = (self.min_duration.is_none() || has(Features::MIN_DURATION))
            && (self.max_duration.is_none() || has(Features::MAX_DURATION));
        let uploaded = self.uploaded_within.is_none() || has(Features::UPLOADED_AFTER);
        let height = self.min_height.is_none() || has(Features::MIN_HEIGHT);
        let criteria = [
            (sort, Criterion::Sort),
            (duration, Criterion::Duration),
            (uploaded, Criterion::Uploaded),
            (height, Criterion::Height),
        ];
        criteria.into_iter().filter(|(fine, _)| !fine).map(|(_, criterion)| criterion).collect()
    }

    /// The part of it that a site can do.
    pub(crate) fn query(&self, site: &Info, now: Timestamp) -> Query {
        let has = |feature| site.features.contains(feature);
        let after = |within: Duration| now.saturating_sub(within.as_secs());
        Query {
            text: self.words.clone(),
            sort: self.sort.filter(|sort| site.sorts.contains(sort)),
            min_duration: self.min_duration.filter(|_| has(Features::MIN_DURATION)),
            max_duration: self.max_duration.filter(|_| has(Features::MAX_DURATION)),
            uploaded_after: self
                .uploaded_within
                .filter(|_| has(Features::UPLOADED_AFTER))
                .map(after),
            min_height: self.min_height.filter(|_| has(Features::MIN_HEIGHT)),
            filters: vec![],
        }
    }

    /// Whether a result can stay. Sites only have some steps for the length, and some don't have any,
    /// but most say how long a video is.
    pub(crate) fn fits(&self, item: &VideoItem) -> bool {
        item.duration.is_none_or(|duration| {
            self.min_duration.is_none_or(|min| duration >= min)
                && self.max_duration.is_none_or(|max| duration <= max)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(features: Features, sorts: Vec<Sort>) -> Info {
        Info {
            id: "a".into(),
            name: "A".into(),
            version: 1,
            site_hosts: vec![],
            media_hosts: vec![],
            login_values: vec![],
            login_addresses: vec![],
            token_page: None,
            settings: vec![],
            features,
            sorts,
            filters: vec![],
        }
    }

    #[test]
    fn asks_a_site_only_for_what_it_can_do() {
        let search = Search {
            words: "a".into(),
            sort: Some(Sort::Newest),
            min_duration: Some(600),
            max_duration: None,
            uploaded_within: Some(Duration::from_secs(100)),
            min_height: Some(1080),
        };
        let all = Features::MIN_DURATION | Features::UPLOADED_AFTER | Features::MIN_HEIGHT;
        let good = info(all, vec![Sort::Newest]);
        assert_eq!(search.missing(&good), []);
        let query = search.query(&good, 1000);
        assert_eq!((query.sort, query.min_duration), (Some(Sort::Newest), Some(600)));
        assert_eq!((query.uploaded_after, query.min_height), (Some(900), Some(1080)));

        let bad = info(Features::SEARCH, vec![]);
        let missing =
            [Criterion::Sort, Criterion::Duration, Criterion::Uploaded, Criterion::Height];
        assert_eq!(search.missing(&bad), missing);
        assert_eq!(Search::new("a").missing(&bad), []);
        let query = search.query(&bad, 1000);
        assert_eq!((query.sort, query.min_duration), (None, None));
        assert_eq!((query.uploaded_after, query.min_height), (None, None));
    }
}
