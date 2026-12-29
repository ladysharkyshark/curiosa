use std::collections::HashSet;

use curiosa_plugin::*;
use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::list::{plain, text};
use crate::{SITE, is_id, page};

const API: &str = "https://xhamster.com/api/front/comment-threads";
/// How many replies to get for each comment.
const REPLIES: usize = 20;

/// The pages of comments are those of the site, each with the replies. The cursor has the page and
/// the video's number, such as `2:123`.
pub async fn comments(video: &str, cursor: Option<&str>) -> Result<CommentPage> {
    let (number, target) = match cursor {
        Some(cursor) => read_cursor(cursor).ok_or(Error::NotFound)?,
        None => {
            if !is_id(video) {
                return Err(Error::NotFound);
            }
            let page = page(&format!("{SITE}/videos/{video}")).await?;
            if page["videoEntity"]["isCommentsDisabled"] == true
                || page["layoutPage"]["commentsProps"]["isDisabled"] == true
            {
                return Ok(CommentPage { items: vec![], next: None });
            }
            (1, target(&page).or_changed("no number of the video")?)
        }
    };
    // The site's own script sets this for every visitor, and repeats it in a header.
    set_cookie(SITE, "x_csrf_token", "1")?;
    let url = format!("{API}/roots?targetId={target}&sort=popular&page={number}");
    let roots = send(Request::get(url)).await?;

    let replies = with_more_replies(&roots).into_iter().map(|root| async move {
        let body = json!({
            "targetId": target, "rootId": root, "loadedIds": [], "count": REPLIES,
        });
        send(Request::post_json(format!("{API}/replies"), &body)).await
    });
    let replies = join_all(replies).await.into_iter().filter_map(|replies| {
        // The comments are still worth showing.
        replies.inspect_err(|error| log::warn!("no replies: {error:?}")).ok()
    });
    let items = read(&roots, &replies.collect::<Vec<_>>())?;
    let paging = &roots["extras"]["paging"];
    let more = paging["active"].as_u64() < paging["maxPages"].as_u64();
    Ok(CommentPage { items, next: more.then(|| format!("{}:{target}", number + 1)) })
}

async fn send(request: Request) -> Result<Value> {
    let request = request.header("X-Csrf-Token", "1").header("Referer", &format!("{SITE}/"));
    Ok(serde_json::from_str(&request.send().await?.text())?)
}

fn read_cursor(cursor: &str) -> Option<(u32, u64)> {
    let (page, target) = cursor.split_once(':')?;
    Some((page.parse().ok()?, target.parse().ok()?))
}

/// The site has two kinds of video pages and one for shorts, and each has the number somewhere else.
fn target(page: &Value) -> Option<u64> {
    let threads = &page["commentsThreadsComponent"]["target"]["id"];
    let list = &page["commentsComponent"]["commentsList"]["target"]["id"];
    let short = &page["layoutPage"]["commentsProps"]["target"]["id"];
    [threads, list, short, &page["videoEntity"]["id"]].into_iter().find_map(Value::as_u64)
}

/// The comments with more replies than the one that comes with them.
fn with_more_replies(roots: &Value) -> Vec<&str> {
    let previews = roots["extras"]["previews"].as_object().into_iter().flatten();
    let more = previews.filter(|(_, preview)| preview["total"].as_u64() > Some(1));
    more.map(|(root, _)| root.as_str()).collect()
}

/// Every comment, followed by its replies.
fn read(roots: &Value, replies: &[Value]) -> Result<Vec<Comment>> {
    let replies: Vec<&Value> =
        replies.iter().filter_map(|answer| answer["replies"].as_array()).flatten().collect();
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for root in roots["roots"].as_array().or_changed("no comments")? {
        let id = &root["id"];
        // The preview is usually among the replies too.
        let preview = id.as_str().map(|id| &roots["extras"]["previews"][id]["preview"]);
        let replies = replies.iter().copied().filter(|reply| reply["threadRootId"] == *id);
        for item in std::iter::once(root).chain(replies).chain(preview) {
            let comment = comment(item).filter(|comment| seen.insert(comment.id.clone()));
            items.extend(comment);
        }
    }
    Ok(items)
}

fn comment(item: &Value) -> Option<Comment> {
    if item["isDeleted"] == true {
        return None;
    }
    Some(Comment {
        id: text(&item["id"])?,
        parent: text(&item["replyToId"]),
        author: text(&item["author"]["name"]).unwrap_or_default(),
        text: plain(&text(&item["text"])?),
        posted: item["created"].as_u64(),
        likes: item["likes"].as_i64().and_then(|likes| likes.try_into().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_replies_after_their_comment() {
        let roots = serde_json::from_str(include_str!("../tests/roots.json")).unwrap();
        assert_eq!(with_more_replies(&roots), ["aa"]);
        let replies = serde_json::from_str(include_str!("../tests/replies.json")).unwrap();
        let comments = read(&roots, &[replies]).unwrap();
        let ids: Vec<_> = comments.iter().map(|comment| comment.id.as_str()).collect();
        assert_eq!(ids, ["aa", "a1", "a2", "bb", "b1", "cc"]);
        assert_eq!((comments[0].text.as_str(), comments[0].likes), ("It's nice", Some(5)));
        assert_eq!(comments[2].parent.as_deref(), Some("a1"));

        // Without the replies there is still the one that comes with the comment.
        assert_eq!(read(&roots, &[]).unwrap().len(), 5);
        assert!(matches!(read(&json!({}), &[]), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn finds_the_number_on_all_kinds_of_pages() {
        let new = json!({ "commentsThreadsComponent": { "target": { "id": 12 } } });
        let old = json!({ "commentsComponent": { "commentsList": { "target": { "id": 13 } } } });
        let short = json!({ "layoutPage": { "commentsProps": { "target": { "id": 14 } } } });
        let numbers = [&new, &old, &short].map(target);
        assert_eq!(numbers, [Some(12), Some(13), Some(14)]);
        assert_eq!(read_cursor("2:12"), Some((2, 12)));
        assert_eq!(read_cursor("2:x"), None);
    }
}
