//! What the site gets to know about someone who is logged in, if they want that.
//!
//! The requests are those of the site's own scripts. Each needs a token from a page that was loaded with the
//! same login.

use curiosa_plugin::*;
use scraper::{ElementRef, Html};
use serde_json::{Value, json};

use crate::list::{all, creator_id};
use crate::video::{self, settings};
use crate::{SITE, is_id, page};

/// Where the site counts views. The rest of the address is signed.
const VIEW: &str = "/svvt/add?";
/// The name under which the last video is kept whose view was reported.
const VIEWED: &str = "viewed";
const VIEWED_SECONDS: u32 = 60 * 60;

/// What the buttons below a video need.
fn buttons(page: &str) -> Result<Value> {
    let (_, script) =
        page.split_once("var WIDGET_RATINGS_LIKE_FAV").or_changed("no buttons for a like")?;
    let (_, json) = script.split_once('=').or_changed("no values for a like")?;
    let mut values = serde_json::Deserializer::from_str(json).into_iter();
    Ok(values.next().or_changed("empty values for a like")??)
}

fn is_logged_in(buttons: &Value) -> bool {
    buttons["loggedIn"] == 1 || buttons["loggedIn"] == true
}

fn has_like(buttons: &Value) -> bool {
    let vote = &buttons["userVotedVideoDetail"];
    vote == 1 || vote == "1" || vote == true
}

/// Whether someone likes the video, if they are logged in.
pub fn liked(page: &str) -> Option<bool> {
    let buttons = buttons(page).ok()?;
    is_logged_in(&buttons).then(|| has_like(&buttons))
}

/// The address that counts a view, from a video's settings or from a Shortie.
pub fn view_ticket(from: &Value) -> Option<String> {
    from["vcServerUrl"].as_str().filter(|path| path.starts_with(VIEW)).map(Into::into)
}

/// The number of the account, which the site's scripts send with a like if the page has one.
fn account_number(page: &str) -> Option<&str> {
    let (_, rest) = page.split_once("var liuIdOrNull")?;
    let value = rest.trim_start().strip_prefix('=')?.trim_start();
    let value = value.trim_start_matches(['"', '\'']);
    let end = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
    Some(&value[..end]).filter(|number| !number.is_empty())
}

/// As the site's scripts do. The answer is JSON.
async fn send(request: Request, from: &str) -> Result<Value> {
    let request = request
        .header("Accept", "application/json, text/javascript, */*; q=0.01")
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Origin", SITE)
        .header("Referer", from);
    let answer = request.send().await?;
    // Nobody has seen all of the answers yet.
    let value = serde_json::from_slice(&answer.body).unwrap_or_default();
    log::debug!("the answer: {}", json_shape(&value));
    Ok(value)
}

pub async fn view(id: String, ticket: Option<String>) -> Result<()> {
    if !is_id(&id) {
        return Err(Error::NotFound);
    }
    let from = video::url(&id);
    let ticket = match ticket.filter(|ticket| ticket.starts_with(VIEW)) {
        Some(ticket) => ticket,
        None => {
            let page = page(&from).await?;
            if !is_logged_in(&buttons(&page)?) {
                return Err(Error::LoginRequired);
            }
            view_ticket(&settings(&page)?).or_changed("no address that counts views")?
        }
    };
    send(Request::get(format!("{SITE}{ticket}")), &from).await?;
    remember(VIEWED, &id, VIEWED_SECONDS);
    Ok(())
}

/// The button of the site switches the like on and off, so this has to know how it is.
pub async fn like(id: String, liked: bool) -> Result<()> {
    if !is_id(&id) {
        return Err(Error::NotFound);
    }
    let from = video::url(&id);
    let page = page(&from).await?;
    let buttons = buttons(&page)?;
    if !is_logged_in(&buttons) {
        return Err(Error::LoginRequired);
    }
    if has_like(&buttons) == liked {
        log::debug!("the site knows that already");
        return Ok(());
    }
    let path = buttons["voteUrl"].as_str().filter(|path| path.starts_with('/'));
    let body = json!({
        "id": buttons["itemId"],
        "vkey": buttons["vkey"],
        "current": buttons["currentUp"],
        "value": 1,
        "token": buttons["token"],
    });
    let url = format!("{SITE}{}", path.or_changed("no address for a like")?);
    let mut request = Request::post_json(url, &body);
    if let Some(number) = account_number(&page) {
        request = request.header("__m", number);
    }
    // The site's page says so once it has reported the view.
    if recall(VIEWED).is_some_and(|viewed| viewed == id) {
        request = request.header("X-SVVT", "1");
    }
    send(request, &from).await.map(drop)
}

/// The button of a creator's page. It has the addresses for models, pornstars, channels and users, which
/// are all different. Such pages can have buttons for others too.
fn subscribe_button(page: &Html) -> Option<ElementRef<'_>> {
    let buttons = ".userButtons .subscribeButton button[data-subscribe-url], \
                   .js-channelSubscribe button[data-subscribe-url]";
    all(page.root_element(), buttons).into_iter().next()
}

/// The path to send, or nothing if the site already knows it.
fn subscribe_path(page: &str, subscribed: bool) -> Result<Option<String>> {
    let page = Html::parse_document(page);
    let button = subscribe_button(&page).or_changed("no button to subscribe")?;
    if button.attr("data-login") == Some("1") {
        return Err(Error::LoginRequired);
    }
    if (button.attr("data-subscribed") == Some("1")) == subscribed {
        return Ok(None);
    }
    let name = if subscribed { "data-subscribe-url" } else { "data-unsubscribe-url" };
    let path = button.attr(name).filter(|path| path.starts_with('/'));
    Ok(Some(path.or_changed("no address to subscribe")?.into()))
}

pub async fn subscribe(creator: String, subscribed: bool) -> Result<()> {
    if creator_id(&format!("/{creator}")).as_ref() != Some(&creator) {
        return Err(Error::NotFound);
    }
    let from = format!("{SITE}/{creator}");
    let Some(path) = subscribe_path(&page(&from).await?, subscribed)? else {
        log::debug!("the site knows that already");
        return Ok(());
    };
    let answer = send(Request::post(format!("{SITE}{path}")), &from).await?;
    if answer["success"] == "PASS" {
        Ok(())
    } else {
        Err(Error::SiteChanged("it didn't take the subscription".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = include_str!("../tests/my-video.html");

    #[test]
    fn knows_what_someone_likes() {
        assert_eq!(liked(VIDEO), Some(false));
        let with = |vote| VIDEO.replace(r#""userVotedVideoDetail":null"#, vote);
        assert_eq!(liked(&with(r#""userVotedVideoDetail":1"#)), Some(true));
        assert_eq!(liked(&with(r#""userVotedVideoDetail":0"#)), Some(false), "a dislike");
        assert_eq!(liked(include_str!("../tests/video.html")), None);
        assert_eq!(liked("<p>"), None);
    }

    #[test]
    fn finds_the_number_of_the_account() {
        assert_eq!(account_number("var liuIdOrNull = 1234567890;"), Some("1234567890"));
        assert_eq!(account_number("var liuIdOrNull = '1234567890';"), Some("1234567890"));
        assert_eq!(account_number("var liuIdOrNull = null;"), None);
        assert_eq!(account_number("<p>"), None);
    }

    #[test]
    fn only_takes_addresses_that_count_views() {
        let ticket = view_ticket(&settings(VIDEO).unwrap()).unwrap();
        assert!(ticket.starts_with("/svvt/add?stype=svv&svalue=943432182&"), "{ticket}");
        assert_eq!(view_ticket(&json!({ "vcServerUrl": "/user/delete" })), None);
        assert_eq!(view_ticket(&json!({})), None);
    }

    #[test]
    fn finds_the_button_of_the_creator() {
        let path = |page: &str, subscribed| subscribe_path(page, subscribed);
        let model = include_str!("../tests/my-model.html");
        let add = "/user/subscribe_add_json?id=1234567890&token=SAMPLE.";
        assert_eq!(path(model, true).unwrap().as_deref(), Some(add));
        assert_eq!(path(model, false), Ok(None));
        let subscribed = model.replace(r#"data-subscribed="0""#, r#"data-subscribed="1""#);
        let remove = "/user/subscribe_remove_json?id=1234567890&token=SAMPLE.";
        assert_eq!(path(&subscribed, false).unwrap().as_deref(), Some(remove));
        assert_eq!(path(&subscribed, true), Ok(None));

        let button = |id, user| {
            format!(
                r#"<div class="subscribeButton"><button data-id="{id}" data-login="{user}"
                data-subscribe-url="/channel/subscribe_add_json?id={id}&amp;token=T"
                data-subscribed="0"></button></div>"#
            )
        };
        let channel = |user| {
            let (own, other) = (button(1, user), button(2, user));
            format!(
                "<ul class='channels'><li>{other}</li></ul>
                <div class='userButtons js-channelSubscribe'>{own}</div>"
            )
        };
        let add = "/channel/subscribe_add_json?id=1&token=T";
        assert_eq!(path(&channel(0), true).unwrap().as_deref(), Some(add));
        assert_eq!(path(&channel(1), true), Err(Error::LoginRequired));
        assert!(matches!(path("<p>", true), Err(Error::SiteChanged(_))));
    }
}
