//! Niches: subjects that someone can follow, on sites that have them.

use std::collections::HashSet;
use std::sync::Arc;

use crate::core::log_problem;
use crate::library::Question;
use crate::types::{Features, Niche, NichePage, ShortsSource, VideoPage};
use crate::{Answer, CallError, Core, FeedState, PageRequest, SiteNiche};

/// The niches of all sites that have some, which goes on as someone scrolls. Like a [`Feed`](crate::Feed),
/// it does no work by itself: send what [`more`](Self::more) returns to [`Core::niches`].
pub struct NicheList {
    words: Option<String>,
    sites: Vec<Source>,
    niches: Vec<Arc<SiteNiche>>,
    known: HashSet<(String, String)>,
}

struct Source {
    id: String,
    cursor: Option<String>,
    state: FeedState,
}

impl NicheList {
    /// What someone searches for, or `None` for all of them.
    pub fn words(&self) -> Option<&str> {
        self.words.as_deref()
    }

    /// The niches so far.
    pub fn niches(&self) -> &[Arc<SiteNiche>] {
        &self.niches
    }

    /// The IDs of the sites, and what they do.
    pub fn sites(&self) -> impl Iterator<Item = (&str, &FeedState)> {
        self.sites.iter().map(|site| (site.id.as_str(), &site.state))
    }

    /// The next page of every site that has one, unless some are still on their way. Call it at the start,
    /// and when someone gets close to the end.
    pub fn more(&mut self) -> Vec<PageRequest> {
        if self.sites.iter().any(|site| matches!(site.state, FeedState::Loading)) {
            return vec![];
        }
        let ready = self.sites.iter_mut().filter(|site| matches!(site.state, FeedState::More));
        ready.map(Source::load).collect()
    }

    /// Tries a site again that failed.
    pub fn retry(&mut self, site: &str) -> Option<PageRequest> {
        let mut sites = self.sites.iter_mut();
        let site = sites.find(|other| other.id == site)?;
        matches!(site.state, FeedState::Failed(_)).then(|| site.load())
    }

    /// Takes the answer to a [`PageRequest`].
    pub fn loaded(&mut self, site: &str, page: Result<NichePage, Arc<CallError>>) {
        let Some(site) = self.sites.iter_mut().find(|other| other.id == site) else { return };
        let page = match page {
            Ok(page) => page,
            Err(error) => return site.state = FeedState::Failed(error),
        };
        // The same page forever would be a bug of the plugin.
        let more = page.next.is_some() && page.next != site.cursor && !page.items.is_empty();
        site.state = if more { FeedState::More } else { FeedState::End };
        site.cursor = page.next;
        for item in page.items {
            if self.known.insert((site.id.clone(), item.id.clone())) {
                self.niches.push(Arc::new(SiteNiche { site: site.id.clone(), item }));
            }
        }
    }
}

impl Source {
    fn load(&mut self) -> PageRequest {
        self.state = FeedState::Loading;
        PageRequest { site: self.id.clone(), cursor: self.cursor.clone() }
    }
}

impl Core {
    /// The sites that are turned on and have niches, by ID.
    pub fn sites_with_niches(&self) -> Vec<String> {
        let off = self.library().settings().sites_off;
        let sites = self.sites().into_iter().filter(|site| {
            let features = site.info().features;
            features.contains(Features::NICHES)
                && !off.contains(&site.info().id)
                && (!features.contains(Features::NEEDS_ACCOUNT)
                    || self.is_logged_in(&site.info().id))
        });
        sites.map(|site| site.info().id.clone()).collect()
    }

    /// The niches that fit some words, or all if there are none.
    pub fn niche_list(&self, words: &str) -> NicheList {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        let source = |id| Source { id, cursor: None, state: FeedState::More };
        NicheList {
            words: (!words.is_empty()).then_some(words),
            sites: self.sites_with_niches().into_iter().map(source).collect(),
            niches: vec![],
            known: HashSet::new(),
        }
    }

    /// Gets a page for a [`NicheList`].
    pub fn niches(&self, words: Option<&str>, request: PageRequest) -> Answer<'static, NichePage> {
        let PageRequest { site, cursor } = request;
        let words = words.map(str::to_owned);
        self.kept(&site, Question::Niches(words.clone()), cursor.clone(), || {
            self.call(&site, |site| async move { site.niches(words, cursor).await })
        })
    }

    /// Details of a niche.
    pub fn niche(&self, site: &str, id: String) -> Answer<'static, Niche> {
        let library = self.library().clone();
        self.kept(site, Question::Niche(id.clone()), None, || {
            self.call(site, |site| async move {
                let item = site.niche(id).await?;
                let niche = SiteNiche { site: site.info().id.clone(), item: item.clone() };
                log_problem(library.looked_up_niche(&niche));
                Ok(item)
            })
        })
    }

    /// The videos of a niche.
    pub(crate) fn niche_videos(
        &self,
        site: &str,
        id: String,
        cursor: Option<String>,
    ) -> Answer<'static, VideoPage> {
        let source = ShortsSource::Niche(id);
        let page = self.call(site, |site| async move { site.shorts(source, cursor).await });
        self.take_shorts(site, page)
    }
}
