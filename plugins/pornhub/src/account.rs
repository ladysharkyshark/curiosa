//! What only someone who is logged in sees.

use curiosa_plugin::*;
use scraper::{ElementRef, Html};

use crate::list::{all, creator_id, first, ids, shape, text, videos};
use crate::{SITE, refused, send};

/// The new videos of everyone that someone follows. Every account has this page, so it is also for
/// finding out whose it is.
const START: &str = "/subscriptions";

/// The lists of who someone follows: the last part of the address, and what it has. The first also
/// has ordinary users.
const FOLLOWED: [(&str, &str); 3] = [
    ("subscriptions", "models"),
    ("pornstar_subscriptions", "pornstars"),
    ("channel_subscriptions", "channels"),
];

/// Fetches a page of the account, and its user name in addresses.
async fn own_page(path: &str) -> Result<(Html, String)> {
    let response = Request::get(format!("{SITE}{path}")).send().await?;
    // Where the site sends everyone else.
    if response.url.strip_prefix(SITE).is_some_and(|path| path.starts_with("/login")) {
        return Err(Error::LoginRequired);
    }
    let page = response.text();
    if let Some(block) = refused(&page) {
        return Err(Error::Blocked(block));
    }
    let page = Html::parse_document(&page);
    let user = user(&page)?;
    Ok((page, user))
}

/// From the menu that every page has for someone who is logged in.
fn user(page: &Html) -> Result<String> {
    let page = page.root_element();
    if let Some(link) = first(page, "#profileMenuDropdown a.username[href]") {
        let id = link.attr("href").and_then(creator_id);
        let name = id.as_deref().and_then(|id| id.strip_prefix("users/"));
        return Ok(name.or_changed("no user name")?.into());
    }
    if first(page, "a[href^='/login']").is_some() {
        return Err(Error::LoginRequired);
    }
    Err(Error::SiteChanged("the page doesn't say whether someone is logged in".into()))
}

pub async fn account() -> Result<Account> {
    let (page, user) = own_page(START).await?;
    let name = first(page.root_element(), "#profileMenuDropdown .js_userName").and_then(text);
    Ok(Account { name: name.unwrap_or(user), premium: false })
}

/// The parts of a cursor: whose list it is, the list, and the page.
fn read_cursor(cursor: &str) -> Option<(&str, usize, u32)> {
    let mut parts = cursor.split(':');
    let (user, list, number) = (parts.next()?, parts.next()?, parts.next()?);
    let fine = parts.next().is_none()
        && creator_id(&format!("/users/{user}")).as_deref() == Some(&*format!("users/{user}"));
    let list = list.parse().ok().filter(|list| fine && *list < FOLLOWED.len())?;
    Some((user, list, number.parse().ok()?))
}

/// Where to go on. The addresses need the user name, which is only known from another page.
async fn start(cursor: Option<String>) -> Result<(String, usize, u32)> {
    match cursor {
        Some(cursor) => {
            let (user, list, number) = read_cursor(&cursor).ok_or(Error::NotFound)?;
            Ok((user.into(), list, number))
        }
        None => Ok((own_page(START).await?.1, 0, 1)),
    }
}

/// The address of a page with a list. The site's own links to the first page have no number.
fn list_url(user: &str, list: &str, number: u32) -> String {
    let end = if number == 1 { String::new() } else { format!("?page={number}") };
    format!("/users/{user}/{list}{end}")
}

pub async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
    let (user, _, number) = start(cursor).await?;
    let (page, _) = own_page(&list_url(&user, "videos/favorites", number)).await?;
    let (items, more) = videos(&page, "ul#moreData", now())?;
    let next = (more || has_more(&page, number)).then(|| format!("{user}:0:{}", number + 1));
    Ok(VideoPage { items, next })
}

/// The videos whose pages someone opened, the last one first.
pub async fn watch_history(cursor: Option<String>) -> Result<VideoPage> {
    let (user, number, last) = match &cursor {
        Some(cursor) => read_history_cursor(cursor).ok_or(Error::NotFound)?,
        None => {
            let (_, user) = own_page(START).await?;
            let response = Request::get(history_url(&user)).send().await?;
            let page = response.text();
            if let Some(block) = refused(&page) {
                return Err(Error::Blocked(block));
            }
            send::remember_account(&page);
            let page = Html::parse_document(&page);
            let (items, _) = videos(&page, HISTORY, now())?;
            return Ok(VideoPage { items, next: next_history(&user, 1, history_pages(&page)) });
        }
    };
    // The button for more, which the page has instead of links, does this.
    let from = history_url(user);
    let request = Request::post(format!("{from}/ajax?o=mr&page={number}"));
    let answer = send::as_script(request, &from).send().await?;
    let list = Html::parse_document(&history_part(&answer.text())?);
    let (items, _) = videos(&list, HISTORY, now())?;
    Ok(VideoPage { items, next: next_history(user, number, last) })
}

const HISTORY: &str = "ul#moreData";

fn history_url(user: &str) -> String {
    format!("{SITE}/users/{user}/videos/recent")
}

/// How many pages there are, from `loadMoreData('…', '12', '1')`.
fn history_pages(page: &Html) -> u32 {
    let button = first(page.root_element(), "#moreDataBtn[onclick*='/videos/recent/ajax']");
    let call = button.and_then(|button| button.attr("onclick")).unwrap_or_default();
    call.split('\'').nth(3).and_then(|number| number.parse().ok()).unwrap_or(1)
}

fn next_history(user: &str, number: u32, last: u32) -> Option<String> {
    (number < last).then(|| format!("{user}:{}:{last}", number + 1))
}

/// Whose history, the page, and the last page.
fn read_history_cursor(cursor: &str) -> Option<(&str, u32, u32)> {
    let (rest, last) = cursor.rsplit_once(':')?;
    let (user, number) = rest.rsplit_once(':')?;
    let fine = creator_id(&format!("/users/{user}")).as_deref() == Some(&*format!("users/{user}"));
    fine.then_some((user, number.parse().ok()?, last.parse().ok()?))
}

/// The answer only has the entries of the list. Some of the site's lists put them into JSON.
fn history_part(answer: &str) -> Result<String> {
    let json: Option<serde_json::Value> = serde_json::from_str(answer).ok();
    let entries = match &json {
        Some(json) => json["itemsHtml"].as_str().or_changed("no entries of the history")?,
        None => answer,
    };
    // What the site's script takes as a wish to load the page again.
    if entries == "REFRESH" {
        return Err(Error::LoginRequired);
    }
    Ok(format!("<ul id='moreData'>{entries}</ul>"))
}

pub async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
    let (user, list, number) = start(cursor).await?;
    let (path, kind) = FOLLOWED[list];
    let (page, _) = own_page(&list_url(&user, path, number)).await?;
    let (items, missing) = match followed(&page) {
        Ok(items) => (items, vec![]),
        // The other lists can still work.
        Err(Error::SiteChanged(why)) => {
            log::warn!("can't read the followed {kind}, page {number}: {why}");
            (vec![], vec![kind.into()])
        }
        Err(error) => return Err(error),
    };
    let next = if missing.is_empty() && has_more(&page, number) {
        Some(format!("{user}:{list}:{}", number + 1))
    } else {
        (list + 1 < FOLLOWED.len()).then(|| format!("{user}:{}:1", list + 1))
    };
    Ok(CreatorPage { items, next, missing })
}

pub async fn new_videos(number: u32) -> Result<VideoPage> {
    let end = if number == 1 { String::new() } else { format!("?page={number}") };
    let (page, _) = own_page(&format!("{START}{end}")).await?;
    let (items, more) = videos(&page, "ul#subscriptionsVideosSection", now())?;
    Ok(VideoPage { items, next: more.then(|| (number + 1).to_string()) })
}

/// Some lists have a button that loads more, which knows the last page.
fn has_more(page: &Html, number: u32) -> bool {
    let button = first(page.root_element(), "#moreDataBtnStream[data-maxpage]");
    let last = button.and_then(|button| button.attr("data-maxpage")?.trim().parse().ok());
    last.is_some_and(|last: u32| number < last)
}

fn followed(page: &Html) -> Result<Vec<CreatorItem>> {
    let page = page.root_element();
    let list = first(page, "ul#moreData").ok_or_else(|| {
        log::debug!("no ul#moreData on the page, only {}", ids(page));
        Error::SiteChanged("no list of creators".into())
    })?;
    let cards = all(list, "li");
    let items: Vec<_> = cards.iter().filter_map(|card| creator(*card)).collect();
    // An empty list can have an entry that says so.
    let is_about_someone = |card: &ElementRef| {
        all(*card, "a[href]").iter().any(|link| link.attr("href").and_then(creator_id).is_some())
    };
    let mut unread =
        cards.iter().filter(|card| is_about_someone(card) && creator(**card).is_none());
    let example = unread.next();
    if let Some(card) = example {
        let count = 1 + unread.count();
        log::debug!("can't read {count} of {} creators, such as\n{}", cards.len(), shape(*card));
    }
    if items.is_empty() && example.is_some() {
        return Err(Error::SiteChanged("no creator in the list can be read".into()));
    }
    Ok(items)
}

/// The lists differ in their classes, so this doesn't rely on them: any link to a creator that has a
/// name will do. In some cards, the first link only has a picture.
fn creator(card: ElementRef) -> Option<CreatorItem> {
    let title = |element: ElementRef, name| {
        let title = element.attr(name).map(str::trim).filter(|title| !title.is_empty());
        title.map(str::to_owned)
    };
    let links = all(card, "a[href]").into_iter();
    let links: Vec<_> =
        links.filter_map(|link| Some((link, creator_id(link.attr("href")?)?))).collect();
    let (_, id) = links.first()?;
    let links = links.iter().filter(|(_, other)| other == id).map(|(link, _)| *link);
    let image = links.clone().find_map(|link| first(link, "img[src]"));
    let name = links.clone().find_map(|link| title(link, "title"));
    let name = name.or_else(|| links.clone().find_map(text));
    let name = name.or_else(|| title(image?, "alt").or_else(|| title(image?, "title")))?;
    let avatar = image.and_then(|image| image.attr("src")).map(Into::into);
    Some(CreatorItem { id: id.clone(), name, avatar, ai: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_is_logged_in() {
        let page = Html::parse_document(include_str!("../tests/my-creators.html"));
        assert_eq!(user(&page).as_deref(), Ok("sample-user-9"));
        let page = Html::parse_document(include_str!("../tests/login.html"));
        assert_eq!(user(&page), Err(Error::LoginRequired));
        assert!(matches!(user(&Html::parse_document("<p>")), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn finds_who_someone_follows() {
        let page = Html::parse_document(include_str!("../tests/my-creators.html"));
        let items = followed(&page).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!((&*items[0].id, &*items[0].name), ("model/sample-model-1", "Sample Name 1"));
        assert!(items[0].avatar.as_ref().unwrap().ends_with("avatar1.jpg"));
        assert!(has_more(&page, 1) && !has_more(&page, 2));
        let page = Html::parse_document(include_str!("../tests/my-channels.html"));
        let items = followed(&page).unwrap();
        assert_eq!((&*items[0].id, &*items[0].name), ("channels/sample-channel-1", "Channel 1"));
        assert!(items[0].avatar.as_ref().unwrap().ends_with("channel1.jpg"));

        let list = |card| Html::parse_document(&format!("<ul id='moreData'><li>{card}</li></ul>"));
        assert_eq!(followed(&list("<p>Nobody yet")), Ok(vec![]));
        assert!(followed(&list("<a href='/model/a'>")).is_err());
        let picture = "<a href='/pornstar/a'><img src='https://x/a.jpg' alt=' A '></a>";
        let items = followed(&list(picture)).unwrap();
        assert_eq!((&*items[0].id, &*items[0].name), ("pornstar/a", "A"));
        assert!(followed(&Html::parse_document("<p>")).is_err());
    }

    #[test]
    fn reads_the_history() {
        let page = Html::parse_document(include_str!("../tests/my-history.html"));
        assert_eq!(videos(&page, HISTORY, 0).unwrap().0.len(), 2);
        assert_eq!(history_pages(&page), 2);
        assert_eq!(history_pages(&Html::parse_document("<p>")), 1, "no button");

        let entries = include_str!("../tests/my-history-2.html");
        let json = serde_json::json!({ "itemsHtml": entries }).to_string();
        for answer in [entries, &json] {
            let page = Html::parse_document(&history_part(answer).unwrap());
            assert_eq!(videos(&page, HISTORY, 0).unwrap().0.len(), 1);
        }
        let end = Html::parse_document(&history_part("").unwrap());
        assert_eq!(videos(&end, HISTORY, 0).unwrap().0.len(), 0);
        assert_eq!(history_part("REFRESH"), Err(Error::LoginRequired));
        assert!(history_part("{}").is_err());

        assert_eq!(next_history("a-b", 1, 2).as_deref(), Some("a-b:2:2"));
        assert_eq!(next_history("a-b", 2, 2), None);
        assert_eq!(read_history_cursor("a-b:2:12"), Some(("a-b", 2, 12)));
        for broken in ["", "a", "a:1", "a/b:1:2", "..:1:2", "a:b:1:2", "a:x:2"] {
            assert_eq!(read_history_cursor(broken), None, "{broken}");
        }
    }

    #[test]
    fn remembers_whose_list_it_is() {
        assert_eq!(read_cursor("a-b:2:7"), Some(("a-b", 2, 7)));
        for broken in ["", "a", "a:0", "a:3:1", "a:0:1:2", "a/b:0:1", "..:0:1", "a?:0:1"] {
            assert_eq!(read_cursor(broken), None, "{broken}");
        }
        assert_eq!(list_url("a", "subscriptions", 1), "/users/a/subscriptions");
        assert_eq!(list_url("a", "videos/favorites", 2), "/users/a/videos/favorites?page=2");
    }
}
