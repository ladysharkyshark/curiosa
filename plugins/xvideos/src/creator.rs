use curiosa_plugin::*;
use scraper::Html;
use serde_json::Value;

use crate::SITE;
use crate::list::{self, address, count, creator_id, first, ids, own_text, plain, text};
use crate::video::conf;

pub fn url(id: &str) -> Result<String> {
    let url = format!("{SITE}/{id}");
    // This also makes sure that the ID has a kind.
    if creator_id(&url).as_deref() == Some(id) { Ok(url) } else { Err(Error::NotFound) }
}

pub fn creator(id: String, url: String, html: &str) -> Result<Creator> {
    let conf = conf(html)?;
    let data = &conf["data"];
    let page = Html::parse_document(html);
    let page = page.root_element();
    let name = plain(&data["user"]["display"]).ok_or_else(|| {
        log::debug!("no name of a creator, only {} and {}", json_shape(data), ids(page));
        Error::SiteChanged("no name".into())
    })?;
    // A number for each section. Paid ones aren't in our lists.
    let videos = data["nb_videos"]["free"].as_object();
    let videos = videos.map(|free| free.values().filter_map(Value::as_u64).sum::<u64>());
    Ok(Creator {
        item: CreatorItem {
            id,
            name,
            avatar: data["user"]["profile_picture"].as_str().and_then(address),
            ai: false,
        },
        url,
        // The text of the button to show more isn't a part of it.
        description: first(page, "#pinfo-aboutme").and_then(own_text),
        videos: videos.and_then(|videos| videos.try_into().ok()),
        subscribers: first(page, "#pinfo-subscribers span")
            .and_then(text)
            .and_then(|text| count(&text)),
    })
}

/// The videos of someone, and whether there are more. Pages start at 0.
pub fn videos(answer: &Value, page: u32, now: Timestamp) -> Result<(Vec<VideoItem>, bool)> {
    if answer["code"] == 404 {
        log::debug!("there is no such page");
        return Ok((vec![], false));
    }
    let items = list::videos(&answer["videos"], now)?;
    let (all, each) = (answer["nb_videos"].as_u64(), answer["nb_per_page"].as_u64());
    let more = all.zip(each).is_some_and(|(all, each)| {
        (u64::from(page) + 1).checked_mul(each).is_some_and(|shown| shown < all)
    });
    Ok((items, more))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_channel() {
        let page = include_str!("../tests/channel.html");
        let creator = creator("channels/a".into(), "u".into(), page).unwrap();
        assert_eq!(creator.item.name, "Sample Channel 1");
        assert!(creator.item.avatar.unwrap().contains("/pp_big.jpg?"));
        assert_eq!(creator.description.as_deref(), Some("Sample about text & more."));
        assert_eq!((creator.videos, creator.subscribers), (Some(83), Some(113_888)));
    }

    #[test]
    fn knows_where_their_videos_end() {
        let answer: Value = serde_json::from_str(include_str!("../tests/videos.json")).unwrap();
        let more = |page| videos(&answer, page, 1_800_000_000).unwrap().1;
        assert_eq!([0, 1, 2].map(more), [true, true, false]);
        let after = json!({ "main_cats": false, "result": false, "code": 404 });
        assert_eq!(videos(&after, 3, 0), Ok((vec![], false)));
        let nothing = json!({ "type": null, "nb_videos": 0, "nb_per_page": 36, "videos": [] });
        assert_eq!(videos(&nothing, 0, 0), Ok((vec![], false)));
        assert!(matches!(videos(&json!({}), 0, 0), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn makes_their_addresses() {
        assert_eq!(url("models/a-b").unwrap(), "https://www.xvideos.com/models/a-b");
        for broken in ["a", "models/a/b", "models/..", "tags/a", "models/a?b", "/models/a"] {
            assert_eq!(url(broken), Err(Error::NotFound), "{broken}");
        }
    }
}
