//! What only someone who is logged in sees, under `/my`.

use curiosa_plugin::*;
use serde_json::Value;

use crate::list::{creator, read_all, text, videos};
use crate::{SITE, initials, is_id};

/// Fetches a page, if it is for someone who is logged in.
async fn own_page(path: &str) -> Result<Value> {
    let response = Request::get(format!("{SITE}/my/{path}")).send().await?;
    // Where the site sends everyone else.
    if response.url.strip_prefix(SITE).is_some_and(|path| path.starts_with("/login")) {
        return Err(Error::LoginRequired);
    }
    let page = initials(&response.text())?;
    header(&page)?;
    Ok(page)
}

/// The top of the page. It says who is logged in.
pub fn header(page: &Value) -> Result<&Value> {
    let header = &page["layout"]["headerWrapperProps"]["headerDesktopProps"];
    match header["headerNavProps"]["isAuth"].as_bool() {
        Some(true) => Ok(header),
        Some(false) => Err(Error::LoginRequired),
        None => Err(Error::SiteChanged("the page doesn't say whether someone is logged in".into())),
    }
}

pub async fn account() -> Result<Account> {
    read_account(&own_page("subscriptions/pornstars").await?)
}

fn read_account(page: &Value) -> Result<Account> {
    let user = &header(page)?["userHeadProps"]["user"];
    Ok(Account { name: text(&user["name"]).or_changed("no user name")?, premium: false })
}

/// The site's own list, without those that someone made. A cursor is its number and a page, such as
/// `5f0c:2`.
pub async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
    let (list, number) = match &cursor {
        Some(cursor) => {
            read_cursor(cursor).filter(|(list, _)| is_id(list)).ok_or(Error::NotFound)?
        }
        // The address of the list is on a page with all lists.
        None => (&*favourites_list(&own_page("favorites/videos").await?)?, 1),
    };
    let end = if number == 1 { String::new() } else { format!("/{number}") };
    let (items, more) = saved(&own_page(&format!("favorites/videos/{list}{end}")).await?)?;
    Ok(VideoPage { items, next: more.then(|| format!("{list}:{}", number + 1)) })
}

fn read_cursor(cursor: &str) -> Option<(&str, u32)> {
    let (list, number) = cursor.split_once(':')?;
    Some((list, number.parse().ok()?))
}

fn favourites_list(page: &Value) -> Result<String> {
    let list = &page["allPlaylistsComponent"]["defaultPlaylistPreview"]["data"]["myPageURL"];
    let id = list.as_str().and_then(|url| url.split_once("/my/favorites/videos/"));
    let id = id.and_then(|(_, id)| id.split(['/', '?', '#']).next()).filter(|id| is_id(id));
    Ok(id.or_changed("no list of favourites")?.into())
}

fn saved(page: &Value) -> Result<(Vec<VideoItem>, bool)> {
    let list = &page["singlePlaylistComponent"]["playlist"];
    let pages = &list["meta"]["pagination"];
    let more = pages["active"].as_u64() < pages["maxPages"].as_u64();
    Ok((videos(&list["list"])?, more))
}

pub async fn watch_history(cursor: Option<String>) -> Result<VideoPage> {
    let number: u32 = cursor.map_or(Ok(1), |cursor| cursor.parse().map_err(|_| Error::NotFound))?;
    let end = if number == 1 { String::new() } else { format!("/{number}") };
    let (items, more) = watched(&own_page(&format!("watch-history{end}")).await?)?;
    Ok(VideoPage { items, next: more.then(|| (number + 1).to_string()) })
}

fn watched(page: &Value) -> Result<(Vec<VideoItem>, bool)> {
    let list = &page["layoutPage"];
    let pages = &list["pagination"];
    let more = pages["active"].as_u64() < pages["maxPages"].as_u64();
    let items = &list["watchVideoListProps"]["videoThumbProps"];
    // Nobody has seen how the page looks without any.
    if items.is_null() && list["totalVideosCount"] == 0 {
        return Ok((vec![], false));
    }
    Ok((videos(items)?, more))
}

/// First the people, then the channels. A cursor is one of them and a page, such as `channels:2`.
pub async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
    let cursor = cursor.as_deref().unwrap_or("pornstars:1");
    let (kind, number) = read_cursor(cursor).ok_or(Error::NotFound)?;
    let read = match kind {
        "pornstars" => people,
        "channels" => channels,
        _ => return Err(Error::NotFound),
    };
    let end = if number == 1 { String::new() } else { format!("/{number}") };
    let page = own_page(&format!("subscriptions/{kind}{end}")).await?;
    let (items, more, missing) = match read(&page) {
        Ok((items, more)) => (items, more, vec![]),
        // The other list can still work.
        Err(Error::SiteChanged(why)) => {
            log::warn!("can't read the followed {kind}: {why}");
            (vec![], false, vec![kind.into()])
        }
        Err(error) => return Err(error),
    };
    let next = match kind {
        _ if more => Some(format!("{kind}:{}", number + 1)),
        "pornstars" => Some("channels:1".into()),
        _ => None,
    };
    Ok(CreatorPage { items, next, missing })
}

fn people(page: &Value) -> Result<(Vec<CreatorItem>, bool)> {
    let list = &page["layoutPage"];
    let items = creators(&list["pornstars"], |person| {
        // Most have only some of them, and some none.
        let avatars = ["logoThumbUrl", "imageThumbUrl", "imageUserAvatarUrl"];
        let avatar = avatars.into_iter().find_map(|key| text(&person[key]));
        Some(CreatorItem { avatar, ..creator(&person["pageURL"], &person["name"], &Value::Null)? })
    })?;
    let pages = &list["paginationProps"];
    Ok((items, pages["currentPageNumber"].as_u64() < pages["lastPageNumber"].as_u64()))
}

fn channels(page: &Value) -> Result<(Vec<CreatorItem>, bool)> {
    let list = &page["channelsSectionComponent"];
    // Without this, they are suggestions.
    if list["isMyProfile"] != true {
        return Err(Error::SiteChanged("not the channels of this account".into()));
    }
    let items = creators(&list["channels"], |channel| {
        creator(&channel["channelURL"], &channel["channelName"], &channel["siteLogoURL"])
    })?;
    // The site doesn't say here whether there are more.
    Ok((items, false))
}

fn creators(
    list: &Value,
    read: impl Fn(&Value) -> Option<CreatorItem>,
) -> Result<Vec<CreatorItem>> {
    let list = list.as_array().or_changed("no list of creators")?;
    read_all(list, "creator", read)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn saved_page(name: &str) -> Value {
        serde_json::from_str(name).unwrap()
    }

    #[test]
    fn knows_who_is_logged_in() {
        let page = saved_page(include_str!("../tests/my-creators.json"));
        assert_eq!(read_account(&page).unwrap().name, "Sample User 9");
        let header = json!({ "headerNavProps": { "isAuth": false } });
        let page = json!({ "layout": { "headerWrapperProps": { "headerDesktopProps": header } } });
        assert_eq!(read_account(&page), Err(Error::LoginRequired));
        assert!(matches!(read_account(&json!({})), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn finds_the_favourites() {
        let page = saved_page(include_str!("../tests/my-lists.json"));
        assert_eq!(favourites_list(&page).as_deref(), Ok("5f0c1a2b"));
        let page = saved_page(include_str!("../tests/my-favourites.json"));
        let (items, more) = saved(&page).unwrap();
        assert_eq!((items.len(), more), (2, true));
        assert_eq!(items[0].id, "sample-video-title-1-xhAbC1d");
    }

    #[test]
    fn finds_what_someone_watched() {
        let page = saved_page(include_str!("../tests/my-history.json"));
        let (items, more) = watched(&page).unwrap();
        assert_eq!((items.len(), more), (2, true));
        assert_eq!(items[0].id, "sample-video-title-1-xhAbC1d");
        assert!(items.iter().all(|item| item.watched.is_some_and(|watched| watched.finished)));
        let page = json!({ "layoutPage": { "totalVideosCount": 0 } });
        assert_eq!(watched(&page).unwrap(), (vec![], false));
        assert!(watched(&json!({ "layoutPage": {} })).is_err());
    }

    #[test]
    fn finds_who_someone_follows() {
        let page = saved_page(include_str!("../tests/my-creators.json"));
        let (items, more) = people(&page).unwrap();
        assert_eq!((items.len(), more), (2, false));
        assert_eq!(
            (&*items[0].id, &*items[0].name),
            ("creators/sample-creator-1", "Sample Name 1")
        );
        assert_eq!(items[1].id, "gay/creators/sample-creator-2");
        assert!(items[1].avatar.as_ref().unwrap().ends_with("image.jpg"));
        let page = saved_page(include_str!("../tests/my-channels.json"));
        assert_eq!(channels(&page).unwrap().0[0].id, "channels/sample-channel-1");
        // Suggestions.
        let page = json!({ "channelsSectionComponent": { "isMyProfile": false, "channels": [] } });
        assert!(channels(&page).is_err());
    }
}
