//! Which shorts a site gets to show: those that it picks, and those of what someone follows.

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core::log_problem;
use crate::library::Seen;
use crate::types::{Error, Features, RequestError, Short, ShortPage, ShortsSource};
use crate::{CallError, Core, Library, LibraryError, Site, SiteVideo};

/// How many of the followed niches and creators are asked for each page. All of them would be too many
/// requests, so they take turns.
const AT_ONCE: usize = 3;
/// How many shorts of what someone follows come before one that the site picked.
const FOLLOWED: usize = 3;

/// Where the next page goes on. In the cursor of the page.
#[derive(Debug, Serialize, Deserialize)]
struct Place {
    /// What the site picks, until that ends.
    picked: Option<Turn>,
    followed: VecDeque<Turn>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Turn {
    source: ShortsSource,
    cursor: Option<String>,
}

impl Place {
    /// In another order each time, so that the same ones don't always come first.
    fn first(site: &dyn Site, library: &Library) -> Result<Self, LibraryError> {
        let (id, features) = (&site.info().id, site.info().features);
        let mut followed = Vec::new();
        if features.contains(Features::NICHES) {
            let niches = library.followed_niches()?.into_iter().filter(|niche| niche.site == *id);
            followed.extend(niches.map(|niche| ShortsSource::Niche(niche.item.id)));
        }
        if features.contains(Features::CREATOR_SHORTS) {
            let all = library.subscriptions()?.into_iter().map(|followed| followed.creator);
            let creators = all.filter(|creator| creator.site == *id);
            followed.extend(creators.map(|creator| ShortsSource::Creator(creator.item.id)));
        }
        fastrand::shuffle(&mut followed);
        let turn = |source| Turn { source, cursor: None };
        let followed = followed.into_iter().map(turn).collect();
        Ok(Self { picked: Some(turn(ShortsSource::Everything)), followed })
    }

    fn write(&self) -> Option<String> {
        let ended = self.picked.is_none() && self.followed.is_empty();
        if ended { None } else { serde_json::to_string(self).ok() }
    }
}

/// Asks a site for its next shorts. Leaves out those that someone has watched, because a niche has the same
/// ones at the top for days.
pub async fn page(
    core: Core,
    site: Arc<dyn Site>,
    cursor: Option<String>,
) -> Result<ShortPage, CallError> {
    let library = core.library();
    let mut place = match &cursor {
        Some(cursor) => serde_json::from_str(cursor).map_err(|_| Error::NotFound)?,
        None => Place::first(&*site, library).unwrap_or_else(|error| {
            log::warn!("{error}");
            let picked = Turn { source: ShortsSource::Everything, cursor: None };
            Place { picked: Some(picked), followed: VecDeque::new() }
        }),
    };
    let seen = library.seen().unwrap_or_else(|error| {
        log_problem(Err(error));
        Seen::default()
    });
    let id = site.info().id.clone();
    let ask = async |turn: &mut Turn| {
        let page = site.shorts(turn.source.clone(), turn.cursor.clone()).await;
        core.note(&id, &page);
        let ShortPage { mut items, next } = page?;
        items.retain(|short| !seen.has(&SiteVideo { site: id.clone(), item: short.item.clone() }));
        // The same page forever would be a bug of the plugin.
        let more = next.is_some() && next != turn.cursor;
        turn.cursor = next;
        Ok::<_, CallError>((items, more))
    };

    let mut problem = None;
    let mut picked = Vec::new();
    // This one alone, because a plugin may need a token first, and can keep it for the others.
    if let Some(mut turn) = place.picked.take() {
        match ask(&mut turn).await {
            Ok((items, more)) => {
                picked = items;
                place.picked = more.then_some(turn);
            }
            // The site has had enough of us, or doesn't know us any more.
            Err(
                error @ CallError::Site(
                    Error::LoginRequired | Error::Request(RequestError::Status(401 | 403 | 429)),
                ),
            ) => return Err(error),
            Err(error) => {
                problem = Some(error);
                place.picked = Some(turn);
            }
        }
    }
    let number = place.followed.len().min(AT_ONCE);
    let mut turns: Vec<_> = place.followed.drain(..number).collect();
    let answers = futures_util::future::join_all(turns.iter_mut().map(ask)).await;
    let mut followed = Vec::new();
    for (turn, answer) in turns.into_iter().zip(answers) {
        match answer {
            Ok((items, more)) => {
                followed.push(items);
                place.followed.extend(more.then_some(turn));
            }
            // It is gone from the site.
            Err(CallError::Site(Error::NotFound)) => {}
            Err(error) => {
                log::warn!("{id}: shorts of something followed are missing: {error}");
                problem.get_or_insert(error);
                place.followed.push_back(turn);
            }
        }
    }
    let items = mix(picked, followed);
    match problem {
        Some(problem) if items.is_empty() => Err(problem),
        _ => Ok(ShortPage { items, next: place.write() }),
    }
}

/// One of each that is followed after the other, and now and then one that the site picked. Those that
/// are too many are left out, or else only they would come at the end.
fn mix(picked: Vec<Short>, followed: Vec<Vec<Short>>) -> Vec<Short> {
    let mut lists: Vec<_> = followed.into_iter().map(Vec::into_iter).collect();
    let mut all = Vec::new();
    loop {
        let before = all.len();
        all.extend(lists.iter_mut().filter_map(Iterator::next));
        if all.len() == before {
            break;
        }
    }
    if all.is_empty() {
        return picked;
    }
    let mut picked = picked.into_iter();
    let mut mixed = Vec::new();
    for (index, short) in all.into_iter().enumerate() {
        mixed.push(short);
        if index % FOLLOWED == FOLLOWED - 1 {
            mixed.extend(picked.next());
        }
    }
    mixed
}
