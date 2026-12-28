use curiosa_plugin::*;
use serde_json::Value;

use crate::list::{creator_id, number, plain, text};
use crate::{SITE, initials};

fn check(id: &str) -> Result<String> {
    let url = format!("{SITE}/{id}");
    if creator_id(&url).as_deref() == Some(id) { Ok(url) } else { Err(Error::NotFound) }
}

/// Where someone's videos are, newest first.
pub fn videos_url(id: &str, page: u32) -> Result<String> {
    let url = check(id)?;
    let list = if id.contains("users/") { "videos" } else { "newest" };
    Ok(if page == 1 { format!("{url}/{list}") } else { format!("{url}/{list}/{page}") })
}

/// Leaves out the login, because the site redirects it to the section that the account uses. Users
/// have no section, but some only show themselves to friends.
pub fn for_everyone(id: &str, request: Request) -> Request {
    if id.starts_with("users/") { request } else { request.without_login() }
}

pub async fn creator(id: String) -> Result<Creator> {
    let url = check(&id)?;
    if let Some(name) = id.strip_prefix("users/") {
        let url = format!("{SITE}/users/profiles/{name}");
        return user(id.clone(), url.clone(), &Request::get(url).send().await?.text());
    }
    let request = for_everyone(&id, Request::get(videos_url(&id, 1)?));
    read(id, url, &crate::read(request).await?)
}

fn read(id: String, url: String, page: &Value) -> Result<Creator> {
    let person = &page["infoComponent"];
    let channel = &page["layoutPage"]["channelLandingInfoProps"];
    let (name, avatar, videos, buttons) = if person.is_object() {
        let top = &person["pornstarTop"];
        (&top["name"], &top["thumbUrl"], &top["videoCount"], &person["subscribeButtonsProps"])
    } else {
        let top = &channel["sponsorChannel"];
        let name = &top["channelName"];
        (name, &top["siteLogoURL"], &top["videoCount"], &channel["subscribeButtonsProps"])
    };
    Ok(Creator {
        item: CreatorItem {
            id,
            name: text(name).or_changed("no name")?,
            avatar: text(avatar),
            ai: false,
        },
        url,
        description: text(&page["aboutMeComponent"]["text"]).map(|html| plain(&html)),
        videos: number(videos),
        subscribers: number(&buttons["subscribeButtonProps"]["subscribers"]),
    })
}

/// Reads the page `users/profiles/name`. The one with a user's videos has no numbers.
fn user(id: String, url: String, html: &str) -> Result<Creator> {
    let page = initials(html)?;
    let user = &page["displayUserModel"];
    Ok(Creator {
        item: CreatorItem {
            id,
            name: text(&user["name"]).or_changed("no name")?,
            avatar: text(&user["thumbURL"]),
            ai: false,
        },
        url,
        description: None,
        videos: number(&page["counters"]["videos"]),
        subscribers: subscribers(html),
    })
}

/// Only the HTML has this: `<span … data-tooltip="7,737"><b>7.7K</b> subscribers</span>`. Other
/// numbers look the same, so the word after it counts.
fn subscribers<T: std::str::FromStr>(html: &str) -> Option<T> {
    let (before, _) = html.split_once("</b> subscriber")?;
    let (_, number) = before.rsplit_once("data-tooltip=\"")?;
    let (number, _) = number.split_once('"')?;
    number.replace(',', "").parse().ok()
}

/// Whether someone shows their profile to friends only. It then has a name, but no list.
pub fn is_private(page: &Value) -> bool {
    page["displayUserModel"].is_object() && !page["videoListComponent"].is_object()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_person() {
        let page = json!({
            "infoComponent": {
                "pornstarTop": { "videoCount": 396, "name": "A", "thumbUrl": "https://x/a.jpg" },
                "subscribeButtonsProps": { "subscribeButtonProps": { "subscribers": 13843 } },
            },
            "aboutMeComponent": { "text": "One<br/>two &amp; <b>three</b>" },
        });
        let creator = read("creators/a".into(), "u".into(), &page).unwrap();
        assert_eq!(creator.item.name, "A");
        assert_eq!((creator.videos, creator.subscribers), (Some(396), Some(13843)));
        assert_eq!(creator.description.as_deref(), Some("One\ntwo & three"));
    }

    #[test]
    fn reads_a_channel_and_a_user() {
        let page = json!({ "layoutPage": { "channelLandingInfoProps": {
            "sponsorChannel": { "videoCount": 337, "channelName": "B", "siteLogoURL": "https://x/b" },
            "subscribeButtonsProps": { "subscribeButtonProps": { "subscribers": 56126 } },
        } } });
        let channel = read("channels/b".into(), "u".into(), &page).unwrap();
        assert_eq!((channel.item.name.as_str(), channel.videos), ("B", Some(337)));
        let changed = read("channels/b".into(), "u".into(), &json!({}));
        assert!(matches!(changed, Err(Error::SiteChanged(_))));

        let html = r#"<script>window.initials={"displayUserModel":{"name":"C"},"counters":{"videos":50}};</script>
            <span data-tooltip="1,234"><b>1.2K</b> comments</span>
            <span data-tooltip="7,737"><b>7.7K</b> subscribers            </span>"#;
        let creator = user("users/c".into(), "u".into(), html).unwrap();
        assert_eq!(creator.item.name, "C");
        assert_eq!((creator.videos, creator.subscribers), (Some(50), Some(7737)));

        // Only for friends.
        let html = r#"<script>window.initials={"displayUserModel":{"name":"D"}};</script>"#;
        let creator = user("users/d".into(), "u".into(), html).unwrap();
        assert_eq!((creator.videos, creator.subscribers), (None, None));
        assert!(is_private(&initials(html).unwrap()));
        assert!(!is_private(&json!({ "profile": {}, "videoListComponent": {} })));
    }

    #[test]
    fn finds_their_videos() {
        let url = |id, page| videos_url(id, page).unwrap();
        assert_eq!(url("gay/creators/a", 1), "https://xhamster.com/gay/creators/a/newest");
        assert_eq!(url("users/a", 2), "https://xhamster.com/users/a/videos/2");
        assert_eq!(videos_url("creators/a/../b", 1), Err(Error::NotFound));
        assert_eq!(videos_url("videos/a", 1), Err(Error::NotFound));
    }
}
