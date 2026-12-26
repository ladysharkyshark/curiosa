use curiosa_plugin::*;
use serde_json::Value;

use crate::list::{creator_id, number, text};
use crate::{SITE, page};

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

pub async fn creator(id: String) -> Result<Creator> {
    let url = check(&id)?;
    read(id.clone(), url, &page(&videos_url(&id, 1)?).await?)
}

fn read(id: String, url: String, page: &Value) -> Result<Creator> {
    let person = &page["infoComponent"];
    let channel = &page["layoutPage"]["channelLandingInfoProps"];
    let user = &page["profile"];
    let (name, avatar, videos, buttons) = if person.is_object() {
        let top = &person["pornstarTop"];
        (&top["name"], &top["thumbUrl"], &top["videoCount"], &person["subscribeButtonsProps"])
    } else if channel.is_object() {
        let top = &channel["sponsorChannel"];
        let name = &top["channelName"];
        (name, &top["siteLogoURL"], &top["videoCount"], &channel["subscribeButtonsProps"])
    } else {
        (&user["name"], &user["thumbURL"], &Value::Null, &Value::Null)
    };
    Ok(Creator {
        item: CreatorItem { id, name: text(name).or_changed("no name")?, avatar: text(avatar) },
        url,
        description: text(&page["aboutMeComponent"]["text"]).map(|html| plain(&html)),
        videos: number(videos),
        subscribers: number(&buttons["subscribeButtonProps"]["subscribers"]),
    })
}

/// Text from simple HTML, which only has line breaks and escaped characters.
fn plain(html: &str) -> String {
    let mut text = String::new();
    for (index, part) in html.split('<').enumerate() {
        // Everything but the first part starts inside of a tag.
        let (tag, rest) =
            if index == 0 { ("", part) } else { part.split_once('>').unwrap_or((part, "")) };
        if tag.starts_with("br") {
            text.push('\n');
        }
        text += rest;
    }
    let escaped = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#039;", "'"), ("&amp;", "&")];
    escaped.into_iter().fold(text, |text, (from, to)| text.replace(from, to))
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
        let page = json!({ "profile": { "name": "C", "thumbURL": "https://x/c" } });
        let user = read("users/c".into(), "u".into(), &page).unwrap();
        assert_eq!((user.item.name.as_str(), user.videos), ("C", None));
        assert!(matches!(
            read("users/c".into(), "u".into(), &json!({})),
            Err(Error::SiteChanged(_))
        ));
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
