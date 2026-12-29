//! RedGIFs, which only has short videos. It has a JSON API, which its own pages use too.

mod item;
mod login;
mod send;

use curiosa_plugin::*;
use serde_json::Value;

const SITE: &str = "https://www.redgifs.com";
const API: &str = "https://api.redgifs.com";
/// The most that its API gives at once.
const COUNT: u32 = 100;
/// For lists that the app mixes with others.
const SHORT_COUNT: u32 = 40;

/// The name under which the token is kept.
const TOKEN: &str = "token";
/// It lasts for a day.
const TOKEN_SECONDS: u32 = 23 * 60 * 60;

struct RedGifs;

impl Plugin for RedGifs {
    type Settings = ();

    fn info() -> Info {
        Info {
            id: "redgifs".into(),
            name: "RedGIFs".into(),
            version: 3,
            site_hosts: vec![
                "www.redgifs.com".into(),
                "api.redgifs.com".into(),
                "auth2.redgifs.com".into(),
            ],
            media_hosts: vec!["*.redgifs.com".into()],
            login_values: vec![],
            // The cookie that keeps someone logged in is only sent there.
            login_addresses: vec![login::TOKEN_PAGE.into()],
            token_page: None,
            settings: Self::Settings::describe(),
            // The owner wants it on the page for shorts only, so it has no start page and no search.
            features: Features::SHORTS
                | Features::CREATOR_SHORTS
                | Features::CREATORS
                | Features::NICHES
                | Features::ACCOUNT
                | Features::SUBSCRIPTIONS
                | Features::SET_LIKED
                | Features::SET_SUBSCRIBED,
            sorts: vec![],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if host != "redgifs.com" && !host.ends_with(".redgifs.com") {
            return None;
        }
        let mut parts = path.split(['?', '#']).next()?.split('/');
        match (parts.next()?, parts.next()?) {
            ("watch" | "ifr", id) => {
                let id = id.to_ascii_lowercase();
                is_id(&id).then_some(Link::Video(id))
            }
            ("users", name) => is_name(name).then(|| Link::Creator(name.into())),
            ("niches", id) => is_name(id).then(|| Link::Niche(id.into())),
            _ => None,
        }
    }

    async fn shorts(source: ShortsSource, cursor: Option<String>) -> Result<ShortPage> {
        let number = page_number(cursor)?;
        let path = match source {
            // "For You".
            ShortsSource::Everything if logged_in() => {
                format!("feeds/for-you?count=50&page={number}")
            }
            ShortsSource::Everything => {
                format!("gifs/search?type=g&order=trending&count={COUNT}&page={number}")
            }
            ShortsSource::Niche(id) => {
                let id = niche_path(&id)?;
                format!("{id}/gifs?type=g&order=hot&count={SHORT_COUNT}&page={number}")
            }
            ShortsSource::Creator(name) => creator_page(&name, SHORT_COUNT, number)?,
        };
        let page = get(&path).await?;
        let next = item::has_more(&page, number).then(|| (number + 1).to_string());
        let mut items = item::shorts(&page)?;
        if let Some(likes) = send::known_likes().await {
            items.iter_mut().for_each(|short| short.liked = Some(likes.contains(&short.item.id)));
        }
        Ok(ShortPage { items, next })
    }

    async fn niches(words: Option<String>, cursor: Option<String>) -> Result<NichePage> {
        let number = page_number(cursor)?;
        let what = match words {
            Some(words) => format!("order=best_match&query={}", encode(&words)),
            None => "order=subscribers".into(),
        };
        let page = get(&format!("niches/search?{what}&count=50&page={number}")).await?;
        let next = item::has_more(&page, number).then(|| (number + 1).to_string());
        Ok(NichePage { items: item::niches(&page)?, next })
    }

    async fn niche(id: String) -> Result<Niche> {
        let page = get(&niche_path(&id)?).await?;
        item::niche_page(id, &page)
    }

    async fn followed_niches(cursor: Option<String>) -> Result<NichePage> {
        login::needed()?;
        let number = page_number(cursor)?;
        let page = followed_niches(number).await?;
        let next = item::has_more(&page, number).then(|| (number + 1).to_string());
        Ok(NichePage { items: item::niches(&page)?, next })
    }

    async fn account() -> Result<Account> {
        login::needed()?;
        let name = item::text(&get("/v1/me").await?["username"]).or_changed("no name")?;
        Ok(Account { name, premium: false })
    }

    async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
        login::needed()?;
        only_page(cursor)?;
        // Neither this nor the website can get more of them, and a second page is an error then.
        let items = item::followed(&get("me/following?count=2000&page=1").await?)?;
        Ok(CreatorPage { items, next: None, missing: vec![] })
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let page = get(&format!("gifs/{id}")).await?;
        let mut video = item::video(id, &page)?;
        video.liked = send::known_likes().await.map(|likes| likes.contains(&video.item.id));
        Ok(video)
    }

    async fn set_liked(video: String, liked: bool) -> Result<()> {
        send::set_liked(&video, liked).await
    }

    async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
        send::set_subscribed(target, subscribed).await
    }

    async fn creator(id: String) -> Result<Creator> {
        let page = get(&creator_page(&id, COUNT, 1)?).await?;
        item::about(id, &page)
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let number = page_number(cursor)?;
        let page = get(&creator_page(&id, COUNT, number)?).await?;
        let next = item::has_more(&page, number).then(|| (number + 1).to_string());
        Ok(VideoPage { items: item::videos(&page)?, next })
    }
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_name(text: &str) -> bool {
    // `..` would lead to another page.
    !text.trim_matches('.').is_empty()
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

/// For lists that the site gives as a whole.
fn only_page(cursor: Option<String>) -> Result<()> {
    if cursor.is_none() { Ok(()) } else { Err(Error::NotFound) }
}

fn page_number(cursor: Option<String>) -> Result<u32> {
    cursor.map_or(Ok(1), |cursor| cursor.parse().map_err(|_| Error::NotFound))
}

/// The newest first, because that is how subscriptions find new ones.
fn creator_page(name: &str, count: u32, number: u32) -> Result<String> {
    if !is_name(name) {
        return Err(Error::NotFound);
    }
    Ok(format!("users/{name}/search?type=g&order=new&count={count}&page={number}"))
}

fn niche_path(id: &str) -> Result<String> {
    if is_name(id) { Ok(format!("niches/{id}")) } else { Err(Error::NotFound) }
}

/// A page of the niches that they follow.
async fn followed_niches(number: u32) -> Result<Value> {
    match number {
        1 => get("niches/following").await,
        _ => get(&format!("niches/following?page={number}")).await,
    }
}

/// Asks the API. Paths are those of version 2, unless they start with a slash.
async fn get(path: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&send(Method::Get, path, None).await?.body)?)
}

/// The same for requests that change something. Their answers say nothing that is needed.
async fn send(method: Method, path: &str, json: Option<&Value>) -> Result<Response> {
    let ask = async |token: &str| ask(method, path, json, token).await;
    if let Some(token) = recall(TOKEN) {
        match ask(&token).await {
            // It has ended, or belongs to an address that the visitor had before.
            Err(Error::Request(RequestError::Status(401))) => log::debug!("needs a new token"),
            answer => return answer,
        }
    }
    let (token, seconds) = if logged_in() {
        login::token().await?
    } else {
        let answer = Request::get(format!("{API}/v2/auth/temporary")).send().await?;
        let answer: Value = serde_json::from_slice(&answer.body)?;
        (answer["token"].as_str().or_changed("no token")?.to_owned(), TOKEN_SECONDS)
    };
    // It goes into a header.
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::SiteChanged("a token with strange characters".into()));
    }
    remember(TOKEN, &token, seconds);
    match ask(&token).await {
        Err(Error::Request(RequestError::Status(401))) if logged_in() => Err(Error::LoginRequired),
        answer => answer,
    }
}

async fn ask(method: Method, path: &str, json: Option<&Value>, token: &str) -> Result<Response> {
    let version = if path.starts_with('/') { "" } else { "/v2/" };
    let url = format!("{API}{version}{path}");
    let request = match json {
        Some(json) => Request { method, ..Request::post_json(url, json) },
        None => Request { method, ..Request::get(url) },
    };
    request.header("Authorization", &format!("Bearer {token}")).send().await
}

curiosa_plugin::export!(RedGifs);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_addresses() {
        let video = |url| match RedGifs::parse_url(url) {
            Some(Link::Video(id)) => Some(id),
            _ => None,
        };
        let found = Some("samplevideoone".to_owned());
        assert_eq!(video("https://www.redgifs.com/watch/samplevideoone#rel=user"), found);
        assert_eq!(video("https://redgifs.com/ifr/SampleVideoOne?a"), found);
        assert_eq!(video("https://www.redgifs.com/watch/"), None);
        assert_eq!(video("https://notredgifs.com/watch/samplevideoone"), None);
        let creator = RedGifs::parse_url("https://www.redgifs.com/users/sample.name_1");
        assert!(matches!(creator, Some(Link::Creator(name)) if name == "sample.name_1"));
        let niche = RedGifs::parse_url("https://www.redgifs.com/niches/sample-niche");
        assert!(matches!(niche, Some(Link::Niche(id)) if id == "sample-niche"));
    }
}
