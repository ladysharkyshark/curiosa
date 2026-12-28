//! Which videos to recommend. How it works, and why, is in `docs/recommendations.md`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use futures_util::future::join_all;

use crate::answers::without_ips;
use crate::core::log_problem;
use crate::text::{fold, words};
use crate::types::{HomeSection, Timestamp, Video, VideoItem};
use crate::{Answer, CallError, Core, LibraryError, PageRequest, SiteVideo, What};

/// With fewer videos than this that someone likes, nobody knows their taste.
pub const FEW: usize = 5;
/// How long a list is.
const LENGTH: usize = 240;
/// In this many videos in a row, at most `SAME_CREATOR` are from the same creator.
const WINDOW: usize = 24;
const SAME_CREATOR: usize = 3;
/// One of this many videos is from a list for everyone.
const SURPRISE: usize = 5;
/// The parts of a score: how similar the words are, and whether the site shows both beside each other.
const WORDS: f32 = 0.6;
const RELATED: f32 = 0.4;
/// How much less something counts after a video that is as similar to it as any.
const SATISFIED: f32 = 0.3;
/// Less than this says nothing, and leaving it out makes ranking faster.
const LEAST: f32 = 0.02;
/// How many videos the slower part looks at.
const FINALISTS: usize = 1500;
/// Someone who saw a video this often and never opened it probably doesn't want it.
const IGNORED: u32 = 3;
/// With fewer videos than this, counting how many have a word says nothing.
const ENOUGH_TO_COUNT: usize = 20;

/// Something that someone likes, or doesn't.
#[derive(Clone, Debug)]
pub(crate) struct Signal {
    /// Of the video in the library, if it is there.
    pub key: Option<i64>,
    pub site: String,
    /// Empty for a creator that they follow.
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub creators: Vec<String>,
    /// Below 0 if they don't like it.
    pub weight: f64,
}

/// A video that can be recommended.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub video: Arc<SiteVideo>,
    /// Of the video in the library, if it is there.
    pub key: Option<i64>,
    /// The videos of the library beside which the site shows it.
    pub related: Vec<i64>,
    /// Whether it is from a list for everyone.
    pub everyone: bool,
    /// Whether they watched or saved it.
    pub known: bool,
    /// How often it was recommended already.
    pub shown: u32,
}

/// A list that was made for someone. See [`Core::recommend`].
#[derive(Clone, Debug, Default)]
pub struct Recommendations {
    /// The best ones first.
    pub videos: Vec<Recommendation>,
    /// Whether too little is known about their taste, so that these are only from lists for everyone.
    pub few: bool,
    pub(crate) made: Timestamp,
    /// Of which sites it can have videos.
    pub(crate) sites: Vec<String>,
}

/// A video in [`Recommendations`].
#[derive(Clone, Debug)]
pub struct Recommendation {
    /// The video.
    pub video: Arc<SiteVideo>,
    /// Why it is there.
    pub reason: Reason,
}

/// The strongest reason for a [`Recommendation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The site shows it beside a video that they like, which has this title.
    Related(String),
    /// It has these words, which videos have that they like.
    Words(String),
    /// They like or follow this creator.
    Creator(String),
    /// It is popular or new on its site.
    Everyone,
}

/// How well the ranking finds what someone likes. See [`Core::measure_recommendations`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    /// How many videos were hidden from it, one after another.
    pub videos: usize,
    /// Of these, how many have tags.
    pub with_tags: usize,
    /// Among how many others each of them was ranked.
    pub others: usize,
    /// How many of the others were better than the one in the middle, from 0 to 1. Chance gives 0.5.
    pub median: f64,
    /// How many of them were better than nine tenths of the others, from 0 to 1. Chance gives 0.1.
    pub in_first_tenth: f64,
}

/// What a video is about, as numbers. Its words, pairs of words, and creators.
type Vector = Vec<(u32, f32)>;

/// The words of all videos, and how much each says.
struct Terms {
    ids: HashMap<String, u32>,
    /// How rare it is in the lists for everyone. Not among videos that someone likes: a word that all of
    /// them have is the most important one, and would count nothing.
    rare: Vec<f32>,
    /// The same for everything that these lists don't have.
    unknown: f32,
}

impl Terms {
    fn new<'a>(everyone: impl Iterator<Item = &'a VideoItem>) -> Self {
        let (mut ids, mut counts, mut videos) = (HashMap::new(), Vec::new(), 0);
        for item in everyone {
            videos += 1;
            for term in of_item(item).into_keys() {
                let id = *ids.entry(term).or_insert(counts.len() as u32);
                if id as usize == counts.len() {
                    counts.push(0);
                }
                counts[id as usize] += 1;
            }
        }
        let rare = |count: usize| {
            if videos < ENOUGH_TO_COUNT {
                1.0
            } else if count * 2 > videos {
                // Such as "the".
                0.0
            } else {
                ((videos + 1) as f32 / (count + 1) as f32).ln()
            }
        };
        Self { ids, unknown: rare(0), rare: counts.into_iter().map(rare).collect() }
    }

    /// Has a length of 1, or is empty.
    fn vector(&mut self, terms: BTreeMap<String, f32>) -> Vector {
        let mut vector: Vector = Vec::with_capacity(terms.len());
        for (term, weight) in terms {
            let next = self.rare.len() as u32;
            let id = *self.ids.entry(term).or_insert(next);
            if id == next {
                self.rare.push(self.unknown);
            }
            vector.push((id, weight * self.rare[id as usize]));
        }
        let length = vector.iter().map(|(_, weight)| weight * weight).sum::<f32>().sqrt();
        vector.retain_mut(|(_, weight)| {
            *weight /= length;
            *weight > 0.0
        });
        vector.sort_unstable_by_key(|(id, _)| *id);
        vector
    }
}

fn add(terms: &mut BTreeMap<String, f32>, term: String, weight: f32) {
    let old = terms.entry(term).or_default();
    *old = old.max(weight);
}

/// Words and pairs of them, so that a tag of two words means more than each of them.
fn add_words(terms: &mut BTreeMap<String, f32>, text: &str, weight: f32) {
    let words = words(text);
    for pair in words.windows(2) {
        add(terms, pair.join(" "), weight);
    }
    for word in words {
        add(terms, word, weight);
    }
}

/// So that a creator is not the same as the words of their name.
const CREATOR: char = '@';

fn add_creator(terms: &mut BTreeMap<String, f32>, name: &str) {
    add(terms, format!("{CREATOR}{}", fold(name.trim())), 1.0);
}

fn of_item(item: &VideoItem) -> BTreeMap<String, f32> {
    let mut terms = BTreeMap::new();
    add_words(&mut terms, &item.title, 1.0);
    if let Some(creator) = &item.creator {
        add_creator(&mut terms, &creator.name);
    }
    terms
}

fn of_signal(signal: &Signal) -> BTreeMap<String, f32> {
    let mut terms = BTreeMap::new();
    add_words(&mut terms, &signal.title, 0.5);
    for tag in &signal.tags {
        add_words(&mut terms, tag, 1.0);
    }
    for creator in &signal.creators {
        add_creator(&mut terms, creator);
    }
    terms
}

/// Everything that is needed to compare videos.
struct Compared {
    /// For every candidate, how similar the signals are that say something about it.
    similar: Vec<Vec<(u32, f32)>>,
    terms: Terms,
    signals: Vec<Vector>,
    candidates: Vec<Vector>,
}

fn compare(signals: &[Signal], candidates: &[Candidate]) -> Compared {
    let everyone = candidates.iter().filter(|candidate| candidate.everyone);
    let mut terms = Terms::new(everyone.map(|candidate| &candidate.video.item));
    let of_signals: Vec<_> = signals.iter().map(|signal| terms.vector(of_signal(signal))).collect();
    let of_candidates: Vec<_> =
        candidates.iter().map(|candidate| terms.vector(of_item(&candidate.video.item))).collect();

    let mut having: HashMap<u32, Vec<(u32, f32)>> = HashMap::new();
    for (index, vector) in of_signals.iter().enumerate() {
        for (term, weight) in vector {
            having.entry(*term).or_default().push((index as u32, *weight));
        }
    }
    let by_key: HashMap<i64, u32> = signals
        .iter()
        .enumerate()
        .filter_map(|(index, signal)| Some((signal.key?, index as u32)))
        .collect();
    let mut scores = vec![0.0; signals.len()];
    let similar = candidates.iter().zip(&of_candidates).map(|(candidate, vector)| {
        scores.fill(0.0);
        for (term, weight) in vector {
            for (signal, other) in having.get(term).into_iter().flatten() {
                scores[*signal as usize] += WORDS * weight * other;
            }
        }
        for signal in candidate.related.iter().filter_map(|key| by_key.get(key)) {
            scores[*signal as usize] += RELATED;
        }
        let similar = scores.iter().enumerate().filter(|(_, score)| **score >= LEAST);
        similar.map(|(signal, score)| (signal as u32, *score)).collect()
    });
    Compared { similar: similar.collect(), terms, signals: of_signals, candidates: of_candidates }
}

/// How similar the most similar candidate is to each signal. Similarities are only comparable for the same
/// signal, because one with many words has few of them in common with anything.
fn closest(signals: usize, similar: &[Vec<(u32, f32)>]) -> Vec<f32> {
    let mut closest = vec![0.0_f32; signals];
    for (signal, similar) in similar.iter().flatten() {
        closest[*signal as usize] = closest[*signal as usize].max(*similar);
    }
    closest
}

/// How much less to like something for each part that it is similar to something disliked.
fn dislikes(signals: &[Signal], closest: &[f32]) -> Vec<f32> {
    // If nothing is really similar, then nothing has to be avoided.
    let of = |(signal, closest): (&Signal, &f32)| -signal.weight.min(0.0) as f32 / closest.max(0.1);
    signals.iter().zip(closest).map(of).collect()
}

/// How much someone would like something, from what they like and don't like.
fn score(similar: &[(u32, f32)], likes: &[f32], dislikes: &[f32]) -> f32 {
    let (mut liked, mut disliked) = (0.0, 0.0);
    for (signal, similar) in similar {
        liked += likes[*signal as usize] * similar;
        disliked += dislikes[*signal as usize] * similar;
    }
    liked * (-disliked).exp()
}

/// Makes a list. The same `seed` gives the same surprises.
pub(crate) fn recommend(
    signals: &[Signal],
    candidates: Vec<Candidate>,
    seed: u64,
) -> Recommendations {
    let compared = compare(signals, &candidates);
    let mut likes: Vec<_> = signals.iter().map(|signal| signal.weight.max(0.0) as f32).collect();
    let closest = closest(signals.len(), &compared.similar);
    let dislikes = dislikes(signals, &closest);
    let few = likes.iter().filter(|weight| **weight > 0.0).count() < FEW;

    let factors: Vec<f32> = candidates
        .iter()
        .map(|candidate| {
            let half = |yes| if yes { 0.5 } else { 1.0 };
            half(candidate.known) * half(candidate.shown >= IGNORED)
        })
        .collect();
    let scores: Vec<_> = compared
        .similar
        .iter()
        .zip(&factors)
        .map(|(similar, factor)| factor * score(similar, &likes, &dislikes))
        .collect();

    let mut surprises: Vec<_> =
        (0..candidates.len()).filter(|index| candidates[*index].everyone).collect();
    if !few {
        let mut sorted: Vec<_> = surprises.iter().map(|index| scores[*index]).collect();
        sorted.sort_by(f32::total_cmp);
        let middle = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        surprises.retain(|index| scores[*index] >= middle);
    }
    surprises.retain(|index| !candidates[*index].known);
    surprises.sort_by_key(|index| {
        let mut hasher = DefaultHasher::new();
        let video = &candidates[*index].video;
        (seed, &video.site, &video.item.id).hash(&mut hasher);
        // What they ignored comes last.
        (candidates[*index].shown >= IGNORED, hasher.finish())
    });

    let mut finalists: Vec<_> =
        (0..candidates.len()).filter(|index| !few && scores[*index] > 0.0).collect();
    finalists.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    finalists.truncate(FINALISTS);

    let creator = |index: usize| candidates[index].video.item.creator.as_ref().map(|who| &who.id);
    let mut taken = HashSet::new();
    let mut same = HashSet::new();
    let mut list: Vec<usize> = Vec::new();
    let mut videos = Vec::new();
    while videos.len() < LENGTH {
        // Not too often the same creator.
        let last = &list[list.len().saturating_sub(WINDOW - 1)..];
        let fits = |index: usize, most: usize| {
            let Some(who) = creator(index) else { return true };
            let site = &candidates[index].video.site;
            let is_same = |other: &&usize| {
                creator(**other) == Some(who) && candidates[**other].video.site == *site
            };
            last.iter().filter(is_same).count() < most
        };
        let surprise = |most| {
            let found =
                surprises.iter().find(|index| !taken.contains(*index) && fits(**index, most));
            found.map(|index| (*index, Reason::Everyone))
        };
        let best = |most| {
            let free =
                finalists.iter().filter(|index| !taken.contains(*index) && fits(**index, most));
            let scores = free.map(|index| {
                (*index, factors[*index] * score(&compared.similar[*index], &likes, &dislikes))
            });
            let best = scores.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
            let (index, _) = best.filter(|(_, score)| *score > 0.0)?;
            Some((index, reason(index, &likes, signals, &candidates, &compared)))
        };
        let next = |most| {
            if few || videos.len() % SURPRISE == SURPRISE - 1 {
                surprise(most).or_else(|| best(most))
            } else {
                best(most).or_else(|| surprise(most))
            }
        };
        // Better too often the same creator than no more videos.
        let Some((index, reason)) = next(SAME_CREATOR).or_else(|| next(usize::MAX)) else { break };
        taken.insert(index);
        // Sites can have the same video twice, and so can two sites.
        let item = &candidates[index].video.item;
        if !same.insert((fold(&item.title), item.duration)) {
            continue;
        }
        // What this is similar to counts less from now on. So every taste gets its share of the list,
        // and not only the strongest.
        for (signal, similar) in &compared.similar[index] {
            likes[*signal as usize] *= 1.0 - SATISFIED * similar / closest[*signal as usize];
        }
        list.push(index);
        videos.push(Recommendation { video: candidates[index].video.clone(), reason });
    }
    Recommendations { videos, few, ..Recommendations::default() }
}

/// The strongest reason for a candidate.
fn reason(
    index: usize,
    likes: &[f32],
    signals: &[Signal],
    candidates: &[Candidate],
    compared: &Compared,
) -> Reason {
    let strength = |(signal, similar): &&(u32, f32)| likes[*signal as usize] * similar;
    let strongest =
        compared.similar[index].iter().max_by(|a, b| strength(a).total_cmp(&strength(b)));
    let Some((strongest, similar)) = strongest else { return Reason::Everyone };
    let signal = &signals[*strongest as usize];
    let is_related = signal.key.is_some_and(|key| candidates[index].related.contains(&key));
    if is_related && *similar <= 2.0 * RELATED && !signal.title.is_empty() {
        return Reason::Related(signal.title.clone());
    }
    let other: HashMap<_, _> = compared.signals[*strongest as usize].iter().copied().collect();
    let shared = compared.candidates[index].iter();
    let shared = shared.filter_map(|(term, weight)| Some((term, weight * other.get(term)?)));
    let term = shared.max_by(|a, b| a.1.total_cmp(&b.1)).and_then(|(term, _)| {
        compared.terms.ids.iter().find(|(_, id)| *id == term).map(|(words, _)| words)
    });
    let Some(term) = term else { return Reason::Everyone };
    if !term.starts_with(CREATOR) {
        return Reason::Words(term.clone());
    }
    // As the site writes it.
    let creator = candidates[index].video.item.creator.as_ref();
    creator.map_or(Reason::Everyone, |creator| Reason::Creator(creator.name.clone()))
}

/// Hides every video that someone likes in turn, and looks how well the others lead to it.
pub(crate) fn measure(signals: &[Signal], candidates: &[Candidate]) -> Option<Measured> {
    let others: Vec<_> =
        candidates.iter().filter(|candidate| candidate.everyone && !candidate.known).collect();
    let hidden: Vec<_> = (0..signals.len())
        .filter(|index| signals[*index].weight > 0.0 && !signals[*index].title.is_empty())
        .collect();
    if others.is_empty() || hidden.len() < 2 {
        return None;
    }
    // Only their titles and creators, as in a list. What a site shows beside them can't be known.
    let mut all: Vec<Candidate> = others.into_iter().cloned().collect();
    let count = all.len();
    for candidate in &mut all {
        candidate.related.clear();
    }
    all.extend(hidden.iter().map(|index| {
        let signal = &signals[*index];
        let creator = signal.creators.last().map(|name| crate::types::CreatorItem {
            id: name.clone(),
            name: name.clone(),
            avatar: None,
            ai: false,
        });
        let item = VideoItem {
            id: signal.id.clone(),
            title: signal.title.clone(),
            thumbnail: None,
            preview: None,
            animation: None,
            duration: None,
            height: None,
            views: None,
            rating: None,
            uploaded: None,
            creator,
            watched: None,
            ai: false,
        };
        Candidate {
            video: Arc::new(SiteVideo { site: signal.site.clone(), item }),
            key: None,
            related: vec![],
            everyone: false,
            known: false,
            shown: 0,
        }
    }));
    let compared = compare(signals, &all);
    let mut likes: Vec<_> = signals.iter().map(|signal| signal.weight.max(0.0) as f32).collect();
    let closest = closest(signals.len(), &compared.similar);
    let dislikes = dislikes(signals, &closest);
    let mut better: Vec<f64> = Vec::new();
    for (place, index) in hidden.iter().enumerate() {
        let weight = std::mem::take(&mut likes[*index]);
        let own = score(&compared.similar[count + place], &likes, &dislikes);
        let scores = compared.similar[..count].iter().map(|other| score(other, &likes, &dislikes));
        // Half of those that are the same, so that knowing nothing is as good as chance.
        let better_ones: f64 = scores
            .map(|other| match other.total_cmp(&own) {
                Ordering::Greater => 1.0,
                Ordering::Equal => 0.5,
                Ordering::Less => 0.0,
            })
            .sum();
        better.push(better_ones / count as f64);
        likes[*index] = weight;
    }
    better.sort_by(f64::total_cmp);
    Some(Measured {
        videos: hidden.len(),
        with_tags: hidden.iter().filter(|index| !signals[**index].tags.is_empty()).count(),
        others: count,
        median: better[better.len() / 2],
        in_first_tenth: better.iter().filter(|better| **better < 0.1).count() as f64
            / better.len() as f64,
    })
}

/// What [`Core::recommend`] returns.
#[derive(Debug)]
pub struct Recommended {
    /// The videos.
    pub list: Recommendations,
    /// The sites that could not be asked for a first list, by ID. There can be videos of them anyway.
    pub failed: Vec<(String, Arc<CallError>)>,
}

impl Core {
    /// Makes a list of videos for someone, only from what is known on this device. It stays the same for
    /// a day, or until [`ask_again`](Self::ask_again) with [`What::Recommended`].
    ///
    /// A site is only asked for what is popular or new, and only if it wasn't in the last day. Needs a Tokio runtime.
    pub fn recommend(&self) -> Answer<'static, Recommended, LibraryError> {
        let core = self.clone();
        Box::pin(async move {
            let library = core.library().clone();
            let sites = core.sites_to_recommend();
            let ids: Vec<_> = sites.iter().map(|(site, _)| site.clone()).collect();
            if let Some(list) = library.last_recommendations(&ids)? {
                return Ok(Recommended { list, failed: vec![] });
            }
            let empty = sites.into_iter().filter(|(site, _)| {
                library.needs_candidates(site).unwrap_or(false) && !core.has_break(site)
            });
            let pages = empty.map(|(site, section)| {
                let request = PageRequest { site: site.clone(), cursor: None };
                let page = core.page(&What::Home(section), request);
                async { (site, page.await) }
            });
            let mut failed = Vec::new();
            for (site, page) in join_all(pages).await {
                match page {
                    // An answer that was kept can be from before everything was collected.
                    Ok(page) => core.collect(&site, &page.items, true),
                    Err(error) => failed.push((site, Arc::new(error))),
                }
            }
            let ranking = {
                let library = library.clone();
                tokio::task::spawn_blocking(move || library.recommend(&ids))
            };
            let list = ranking.await.unwrap_or_else(|error| {
                log::error!("could not recommend anything: {error}");
                Ok(Recommendations::default())
            })?;
            log::info!("recommends {} videos", list.videos.len());
            // Otherwise it can be better when someone comes back.
            if failed.is_empty() && !list.videos.is_empty() {
                library.keep_recommendations(&list);
            }
            Ok(Recommended { list, failed })
        })
    }

    /// The sites that are turned on, and the list for everyone that each of them has.
    fn sites_to_recommend(&self) -> Vec<(String, HomeSection)> {
        let mut sites: Vec<(String, HomeSection)> = Vec::new();
        for section in [HomeSection::Popular, HomeSection::Newest] {
            for (site, _) in self.feed(What::Home(section)).sites() {
                if sites.iter().all(|(other, _)| other != site) {
                    sites.push((site.to_owned(), section));
                }
            }
        }
        sites
    }

    /// Learns from the page of a video that someone watches. Call it right after
    /// [`Library::open_video`](crate::Library::open_video). `id` is the one that was opened.
    pub(crate) fn learn(&self, site: &str, id: &str, video: &Video) {
        let mut video = video.clone();
        let server = self.site(site).and_then(|site| site.server().map(str::to_owned));
        without_ips(&mut video.related, server.as_deref());
        log_problem(self.library().learn(site, id, &video));
    }

    /// Remembers the videos of a list, so that they can be recommended.
    pub(crate) fn collect(&self, site: &str, items: &[VideoItem], everyone: bool) {
        let mut items = items.to_vec();
        let server = self.site(site).and_then(|site| site.server().map(str::to_owned));
        without_ips(&mut items, server.as_deref());
        log_problem(self.library().collect(site, &items, everyone));
    }

    /// Call it when a video in [`Recommendations`] becomes visible, once for each list. Someone who sees
    /// it often without opening it gets others.
    pub fn recommendation_shown(&self, video: &SiteVideo) {
        log_problem(self.library().recommendation_shown(video));
    }

    /// Finds out how well recommendations fit someone, only with what is on this device. `None` if too
    /// little is known. Can take some seconds.
    pub fn measure_recommendations(&self) -> Result<Option<Measured>, LibraryError> {
        let library = self.library();
        let sites: Vec<_> = self.sites_to_recommend().into_iter().map(|(site, _)| site).collect();
        Ok(measure(&library.signals()?, &library.candidates(&sites)?))
    }
}

#[cfg(test)]
mod tests;
