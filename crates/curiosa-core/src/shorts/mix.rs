//! Which shorts a site gets to show: those that it picks, and those of what someone follows.

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core::log_problem;
use crate::library::Seen;
use crate::types::{Error, Features, RequestError, Short, ShortPage, ShortsSource};
use crate::{CallError, Core, Library, LibraryError, Site, SiteVideo};

/// How many of the followed niches are asked for each page, and as many creators. All of them would be
/// too many requests, so they take turns.
const AT_ONCE: usize = 2;
/// How many of each can get a turn. Someone can follow thousands, and all are in the cursor. The next
/// time, it is others.
const MOST: usize = 50;
/// How many shorts of what someone follows come before one that the site picked.
const FOLLOWED: usize = 3;

/// Where the next page goes on. In the cursor of the page.
#[derive(Debug, Serialize, Deserialize)]
struct Place {
    /// What the site picks, until that ends.
    picked: Option<Turn>,
    /// Apart from the creators, because those are often so many that no niche would get a turn.
    #[serde(default)]
    niches: VecDeque<Turn>,
    #[serde(default)]
    creators: VecDeque<Turn>,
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
        let (mut niches, mut creators) = (Vec::new(), Vec::new());
        if features.contains(Features::NICHES) {
            let all = library.followed_niches()?.into_iter().filter(|niche| niche.site == *id);
            niches.extend(all.map(|niche| ShortsSource::Niche(niche.item.id)));
        }
        if features.contains(Features::CREATOR_SHORTS) {
            let all = library.subscriptions()?.into_iter().map(|followed| followed.creator);
            let all = all.filter(|creator| creator.site == *id);
            creators.extend(all.map(|creator| ShortsSource::Creator(creator.item.id)));
        }
        let turn = |source| Turn { source, cursor: None };
        let [niches, creators] = [niches, creators].map(|mut all| {
            fastrand::shuffle(&mut all);
            all.into_iter().take(MOST).map(turn).collect()
        });
        Ok(Self { picked: Some(turn(ShortsSource::Everything)), niches, creators })
    }

    fn write(&self) -> Option<String> {
        let ended = self.picked.is_none() && self.niches.is_empty() && self.creators.is_empty();
        if ended { None } else { serde_json::to_string(self).ok() }
    }

    /// Those whose turn it is. If there are too few niches, more creators, and the other way around.
    fn take_turns(&mut self) -> Vec<Turn> {
        let niches =
            self.niches.len().min(AT_ONCE.max((2 * AT_ONCE).saturating_sub(self.creators.len())));
        let creators = self.creators.len().min(2 * AT_ONCE - niches);
        self.niches.drain(..niches).chain(self.creators.drain(..creators)).collect()
    }

    /// Puts one behind the others.
    fn again(&mut self, turn: Turn) {
        match turn.source {
            ShortsSource::Niche(_) => self.niches.push_back(turn),
            _ => self.creators.push_back(turn),
        }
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
            Place { picked: Some(picked), niches: VecDeque::new(), creators: VecDeque::new() }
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
    let mut turns = place.take_turns();
    let answers = futures_util::future::join_all(turns.iter_mut().map(ask)).await;
    let mut followed = Vec::new();
    for (turn, answer) in turns.into_iter().zip(answers) {
        match answer {
            Ok((items, more)) => {
                followed.push(items);
                if more {
                    place.again(turn);
                }
            }
            // It is gone from the site.
            Err(CallError::Site(Error::NotFound)) => {}
            Err(error) => {
                log::warn!("{id}: shorts of something followed are missing: {error}");
                problem.get_or_insert(error);
                place.again(turn);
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
