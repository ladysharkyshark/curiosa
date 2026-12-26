//! What only someone who is logged in sees.

use curiosa_plugin::*;
use scraper::{ElementRef, Html};

use crate::list::{all, creator_id, first, text, videos};
use crate::{SITE, refused};

/// A page that every account has, for finding out whose it is.
const START: &str = "/subscriptions";

/// The lists of who someone follows, by the last part of their address. The first has models and
/// ordinary users.
const FOLLOWED: [&str; 3] = ["subscriptions", "pornstar_subscriptions", "channel_subscriptions"];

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

pub async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
    let (user, list, number) = start(cursor).await?;
    let (page, _) = own_page(&list_url(&user, FOLLOWED[list], number)).await?;
    let items = followed(&page)?;
    let next = if has_more(&page, number) {
        Some(format!("{user}:{list}:{}", number + 1))
    } else {
        (list + 1 < FOLLOWED.len()).then(|| format!("{user}:{}:1", list + 1))
    };
    Ok(CreatorPage { items, next })
}

/// Some lists have a button that loads more, which knows the last page.
fn has_more(page: &Html, number: u32) -> bool {
    let button = first(page.root_element(), "#moreDataBtnStream[data-maxpage]");
    let last = button.and_then(|button| button.attr("data-maxpage")?.trim().parse().ok());
    last.is_some_and(|last: u32| number < last)
}

fn followed(page: &Html) -> Result<Vec<CreatorItem>> {
    let list = first(page.root_element(), "ul#moreData").or_changed("no list of creators")?;
    let cards = all(list, "li");
    let items: Vec<_> = cards.iter().filter_map(|card| creator(*card)).collect();
    // An empty list can have an entry that says so.
    let is_about_someone = |card: &ElementRef| {
        all(*card, "a[href]").iter().any(|link| link.attr("href").and_then(creator_id).is_some())
    };
    if items.is_empty() && cards.iter().any(is_about_someone) {
        return Err(Error::SiteChanged("no creator in the list can be read".into()));
    }
    Ok(items)
}

fn creator(card: ElementRef) -> Option<CreatorItem> {
    // The second ones are for channels.
    let link = first(card, "a.usernameLink[href]").or_else(|| first(card, ".wtitle a[href]"))?;
    let avatar = first(card, "img.avatar").or_else(|| first(card, "a[href^='/channels/'] > img"));
    let avatar = avatar.and_then(|image| image.attr("src"));
    Some(CreatorItem {
        id: creator_id(link.attr("href")?)?,
        name: link.attr("title").filter(|name| !name.is_empty()).map(Into::into).or(text(link))?,
        avatar: avatar.map(Into::into),
    })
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
        assert!(followed(&Html::parse_document("<p>")).is_err());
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
