use curiosa_plugin::*;
use scraper::{Html, Node};
use serde_json::Value;

use crate::list::{ago, plain};
use crate::video::conf;
use crate::{SITE, get, video_url};

/// The site gives ten at a time, each with its replies. It starts again from the top without the IDs of
/// all comments that it already gave, so the cursor has those after the video's number: `123:456,789`.
pub async fn comments(video: &str, cursor: Option<&str>) -> Result<CommentPage> {
    let (number, loaded) = match cursor {
        Some(cursor) => read_cursor(cursor).ok_or(Error::NotFound)?,
        None => {
            let conf = conf(&get(video_url(video)?).await?)?;
            (conf["data"]["id_video"].as_u64().or_changed("no number for the comments")?, "")
        }
    };
    let answer: Value = serde_json::from_str(&request(number, loaded).send().await?.text())?;
    read(&answer, number, loaded, now())
}

fn request(number: u64, loaded: &str) -> Request {
    let last = loaded.rsplit(',').next().filter(|last| !last.is_empty()).unwrap_or("0");
    let body = format!("loaded_ids={}&load_all=0&site=", loaded.replace(',', "%2C"));
    let url = format!("{SITE}/threads/video-comments/get-posts/top/{number}/0/{last}");
    Request { method: Method::Post, body: body.into(), ..Request::get(url) }
        .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .header("X-Requested-With", "XMLHttpRequest")
}

fn read_cursor(cursor: &str) -> Option<(u64, &str)> {
    let (number, loaded) = cursor.split_once(':')?;
    let fine = loaded.split(',').all(|id| id.parse::<u64>().is_ok());
    Some((number.parse().ok()?, fine.then_some(loaded)?))
}

fn read(answer: &Value, number: u64, loaded: &str, now: Timestamp) -> Result<CommentPage> {
    let thread = &answer["posts"];
    if !thread["ids"].is_array() {
        log::debug!("no comments in {}", json_shape(answer));
        return Err(Error::SiteChanged("no comments".into()));
    }
    let mut items = Vec::new();
    let mut ids: Vec<&str> = loaded.split(',').filter(|id| !id.is_empty()).collect();
    let before = ids.len();
    for (id, post) in posts(thread) {
        if !ids.contains(&id) {
            ids.push(id);
        }
        let Some(top) = comment(id, None, post, now) else { continue };
        items.push(top);
        let replies = posts(&post["replies"]).into_iter();
        items.extend(replies.filter_map(|(reply, post)| comment(reply, Some(id), post, now)));
    }
    // Without a new one, the next page would be the same again.
    let more = ids.len() > before && thread["nb_after"].as_u64() > Some(0);
    Ok(CommentPage { items, next: more.then(|| format!("{number}:{}", ids.join(","))) })
}

/// The comments of a thread, in the site's order. It names more than it has.
fn posts(thread: &Value) -> Vec<(&str, &Value)> {
    let ids = thread["ids"].as_array().into_iter().flatten().filter_map(Value::as_str);
    ids.filter_map(|id| Some((id, thread["posts"].get(id)?))).collect()
}

fn comment(id: &str, parent: Option<&str>, post: &Value, now: Timestamp) -> Option<Comment> {
    let votes = |key: &str| post["votes"][key].as_i64();
    Some(Comment {
        id: id.into(),
        parent: parent.map(Into::into),
        author: plain(&post["name"]).unwrap_or_default(),
        text: message(post["message"].as_str()?)?,
        posted: post["time_diff"].as_str().and_then(|text| ago(text, now)),
        likes: votes("nb")
            .and_then(|good| good.checked_sub(votes("nbb").unwrap_or(0)))
            .and_then(|likes| likes.try_into().ok()),
    })
}

/// The text of a comment, with its line breaks.
fn message(html: &str) -> Option<String> {
    let mut text = String::new();
    for node in Html::parse_fragment(html).root_element().descendants() {
        match node.value() {
            Node::Text(part) => text += part,
            Node::Element(element) if element.name() == "br" => text.push('\n'),
            _ => {}
        }
    }
    let text = text.trim();
    (!text.is_empty()).then(|| text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_comments_and_replies() {
        let answer = serde_json::from_str(include_str!("../tests/comments.json")).unwrap();
        let page = read(&answer, 80_000_001, "", 1_800_000_000).unwrap();
        // One of the IDs has no comment yet.
        assert_eq!(page.items.len(), 3);
        let first = &page.items[0];
        assert_eq!((first.author.as_str(), first.likes), ("Sample User 1", Some(1)));
        assert_eq!(first.text, "Sample café\ncomment & text");
        assert_eq!(first.posted, Some(1_800_000_000 - 365 * 86_400));
        assert_eq!(page.items[1].parent.as_ref(), Some(&first.id));
        assert_eq!(page.items[2].parent, None);
        let ids = "1100000000000000001,1100000000000000002";
        assert_eq!(page.next, Some(format!("80000001:{ids}")));
        // The same comments again, so there is no next page.
        assert_eq!(read(&answer, 80_000_001, ids, 1_800_000_000).unwrap().next, None);
    }

    #[test]
    fn asks_for_comments_after_all_it_has() {
        let sent = |cursor| {
            let (number, loaded) = read_cursor(cursor).unwrap();
            let request = request(number, loaded);
            (request.url, String::from_utf8(request.body).unwrap())
        };
        let (url, body) = sent("80000001:12,34");
        assert!(url.ends_with("/get-posts/top/80000001/0/34"));
        assert_eq!(body, "loaded_ids=12%2C34&load_all=0&site=");
        assert_eq!(request(80_000_001, "").body, b"loaded_ids=&load_all=0&site=");
        for broken in ["1/2:3", "1:2,a", "1:", "1"] {
            assert_eq!(read_cursor(broken), None, "{broken}");
        }
    }
}
