//! Tells the site what someone likes and follows, as its own pages do.

use curiosa_plugin::*;
use serde_json::{Value, json};

use crate::{followed_niches, get, is_id, is_name, item, login, niche_path, send};

/// The name under which the videos that someone likes are kept, because no video says it itself.
const LIKES: &str = "likes";
const LIKES_SECONDS: u32 = 10 * 60;
/// How many pages of followed niches to look through.
const MAX_PAGES: u32 = 20;

/// The IDs of all videos that someone likes, or nothing if the site doesn't say. The videos can be shown
/// without it.
pub async fn known_likes() -> Option<Vec<String>> {
    if !logged_in() {
        return None;
    }
    if let Some(likes) = recall(LIKES) {
        return Some(likes.split_whitespace().map(Into::into).collect());
    }
    match likes().await {
        Ok(likes) => {
            remember(LIKES, &likes.join(" "), LIKES_SECONDS);
            Some(likes)
        }
        Err(error) => {
            log::warn!("can't read which videos are liked: {error:?}");
            None
        }
    }
}

async fn likes() -> Result<Vec<String>> {
    read_likes(&get("likes").await?)
}

fn read_likes(answer: &Value) -> Result<Vec<String>> {
    let Some(ids) = answer.as_array() else {
        return Err(Error::SiteChanged(format!("no list of likes in {}", json_shape(answer))));
    };
    let likes: Vec<_> =
        ids.iter().filter_map(Value::as_str).filter(|id| is_id(id)).map(str::to_owned).collect();
    if likes.is_empty() && !ids.is_empty() {
        return Err(Error::SiteChanged(format!("no like in {}", json_shape(answer))));
    }
    Ok(likes)
}

pub async fn set_liked(video: &str, liked: bool) -> Result<()> {
    login::needed()?;
    if !is_id(video) {
        return Err(Error::NotFound);
    }
    if likes().await?.iter().any(|id| id == video) == liked {
        return Ok(());
    }
    let path = format!("gifs/{video}/like");
    // Where on the site it was liked. This is what it says if it doesn't know.
    let sent = if liked {
        let place = json!({ "context": null, "source": "other", "source_id": null, "position": 1 });
        send(Method::Put, &path, Some(&place)).await
    } else {
        send(Method::Delete, &path, Some(&json!({ "context": null }))).await
    };
    // It may have arrived even if there was no answer.
    remember(LIKES, "", 0);
    sent.map(drop)
}

pub async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
    login::needed()?;
    match target {
        FollowTarget::Creator(name) => {
            if !is_name(&name) {
                return Err(Error::NotFound);
            }
            // Without a look at the list of them, because it ends at 2,000.
            let path = format!("/v1/me/follows/{name}");
            if subscribed {
                // As the button on their own page does.
                let place = json!({ "source": "profile", "source_id": null, "position": 1 });
                send(Method::Put, &path, Some(&place)).await?;
            } else {
                match send(Method::Delete, &path, None).await {
                    // They didn't follow them, or the creator is gone.
                    Err(Error::NotFound) => (),
                    answer => drop(answer?),
                }
            }
        }
        FollowTarget::Niche(id) => {
            let path = format!("{}/subscription", niche_path(&id)?);
            if follows_niche(&id).await? == subscribed {
                return Ok(());
            }
            let method = if subscribed { Method::Post } else { Method::Delete };
            send(method, &path, None).await?;
        }
    }
    Ok(())
}

/// Looks through all pages of the niches that they follow.
async fn follows_niche(id: &str) -> Result<bool> {
    for number in 1..=MAX_PAGES {
        let page = followed_niches(number).await?;
        if item::niches(&page)?.iter().any(|niche| niche.id == id) {
            return Ok(true);
        }
        if !item::has_more(&page, number) {
            return Ok(false);
        }
    }
    Err(Error::SiteChanged("the followed niches never end".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_likes() {
        assert_eq!(read_likes(&json!(["one", "two"])), Ok(vec!["one".into(), "two".into()]));
        assert_eq!(read_likes(&json!([])), Ok(vec![]));
        assert!(matches!(read_likes(&json!([{ "id": "one" }])), Err(Error::SiteChanged(_))));
        assert!(matches!(read_likes(&json!({ "likes": [] })), Err(Error::SiteChanged(_))));
    }
}
