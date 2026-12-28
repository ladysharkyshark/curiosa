//! What the site gets to know about someone who is logged in, if they want that. The requests are those of
//! the site's own scripts.

use curiosa_plugin::*;
use serde_json::{Value, json};

use crate::account::header;
use crate::{SITE, creator, is_id, page};

const API: &str = "https://xhamster.com/api/front";

/// Whether someone likes the video of this page, if they are logged in.
pub fn liked(page: &Value) -> Option<bool> {
    header(page).ok()?;
    // 1 is a like, -1 a dislike, and 0 neither.
    page["ratingComponent"]["ratingModel"]["state"].as_i64().map(|state| state == 1)
}

async fn send(path: &str, body: &Value, from: &str) -> Result<Value> {
    // The site's own script sets this for every visitor, and repeats it in a header.
    set_cookie(SITE, "x_csrf_token", "1")?;
    let request = Request::post_json(format!("{API}/{path}"), body)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("X-Csrf-Token", "1")
        .header("Origin", SITE)
        .header("Referer", from);
    let answer = request.send_any().await?;
    let status = answer.status;
    let value: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    // Nobody has seen all of the answers yet.
    log::debug!("the answer: {}", json_shape(&value));
    match status {
        200..300 => Ok(value),
        401 => Err(Error::LoginRequired),
        403 if value["extras"]["showCaptcha"] == true => Err(Error::Blocked(Block::Challenge)),
        status => Err(RequestError::Status(status).into()),
    }
}

pub async fn like(id: String, liked: bool) -> Result<()> {
    if !is_id(&id) {
        return Err(Error::NotFound);
    }
    let from = format!("{SITE}/videos/{id}");
    let page = page(&from).await?;
    header(&page)?;
    let model = &page["ratingComponent"]["ratingModel"];
    let state = model["state"].as_i64().or_changed("no state of the like")?;
    if state == 2 {
        // Nobody can rate this one.
        return Err(Error::Unsupported);
    }
    if (state == 1) == liked {
        log::debug!("the site knows that already");
        return Ok(());
    }
    let number = model["entityID"].as_u64().or_changed("no number for a like")?;
    if !liked {
        return send("rating/undo-video", &json!({ "videoId": number }), &from).await.map(drop);
    }
    let body = json!({ "entityModel": "videoModel", "entityId": number, "isLike": true });
    match &send("rating/rate", &body, &from).await?["result"] {
        Value::Bool(false) => Err(Error::SiteChanged("it didn't take the like".into())),
        _ => Ok(()),
    }
}

/// What the site calls this creator, and whether someone follows them, if the page says so.
fn creator_of(page: &Value) -> Result<(&str, u64, Option<bool>)> {
    let person = &page["infoComponent"]["subscribeButtonsProps"];
    let channel = &page["layoutPage"]["channelLandingInfoProps"]["subscribeButtonsProps"];
    let user = &page["displayUserModel"];
    let button = [person, channel].into_iter().map(|props| &props["subscribeButtonProps"]);
    // The page of a user can have buttons for others, but none for the user.
    let who = button.chain([user]).find(|who| who["id"].is_u64());
    let who = who.or_changed("no number to subscribe")?;
    let model = who["modelName"].as_str().or_changed("no kind of creator")?;
    let number = who["id"].as_u64().or_changed("no number to subscribe")?;
    Ok((model, number, who["subscribed"].as_bool()))
}

pub async fn subscribe(id: String, subscribed: bool) -> Result<()> {
    let from = match id.strip_prefix("users/") {
        Some(name) if is_id(name) => format!("{SITE}/users/profiles/{name}"),
        _ => creator::videos_url(&id, 1)?,
    };
    let page = page(&from).await?;
    header(&page)?;
    let (model, number, now) = creator_of(&page)?;
    if now == Some(subscribed) {
        log::debug!("the site knows that already");
        return Ok(());
    }
    let body = json!({ "entityModel": model, "entityID": number, "state": subscribed });
    send("subscribe/entity", &body, &from).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(state: i64, logged_in: bool) -> Value {
        json!({
            "layout": { "headerWrapperProps": { "headerDesktopProps": {
                "headerNavProps": { "isAuth": logged_in }
            } } },
            "ratingComponent": { "ratingModel": { "entityID": 1, "state": state } },
        })
    }

    #[test]
    fn knows_what_someone_likes() {
        let liked = |state, logged_in| liked(&page(state, logged_in));
        assert_eq!(
            (liked(1, true), liked(0, true), liked(-1, true)),
            (Some(true), Some(false), Some(false))
        );
        assert_eq!(liked(0, false), None);
        assert_eq!(super::liked(&json!({})), None);
    }

    #[test]
    fn knows_every_kind_of_creator() {
        let button = |model| {
            json!({
                "subscribeButtonProps": { "modelName": model, "id": 7, "subscribed": true }
            })
        };
        let person =
            json!({ "infoComponent": { "subscribeButtonsProps": button("pornstarModel") } });
        assert_eq!(creator_of(&person), Ok(("pornstarModel", 7, Some(true))));
        let channel = json!({ "layoutPage": { "channelLandingInfoProps": {
            "subscribeButtonsProps": button("channelModel")
        } } });
        assert_eq!(creator_of(&channel), Ok(("channelModel", 7, Some(true))));
        let user = json!({
            "displayUserModel": { "modelName": "userModel", "id": 8 },
            "pornstarSectionComponent": { "pornstar": { "subscriptionModel": { "id": 9 } } },
        });
        assert_eq!(creator_of(&user), Ok(("userModel", 8, None)));
        assert!(creator_of(&json!({})).is_err());
    }
}
