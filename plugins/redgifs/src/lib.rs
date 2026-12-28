//! RedGIFs, which only has short videos. It has a JSON API, which its own pages use too.

mod item;

use curiosa_plugin::*;
use serde_json::Value;

const SITE: &str = "https://www.redgifs.com";
const API: &str = "https://api.redgifs.com/v2";
/// The most that its API gives at once.
const COUNT: u32 = 100;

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
            version: 1,
            site_hosts: vec!["www.redgifs.com".into(), "api.redgifs.com".into()],
            media_hosts: vec!["*.redgifs.com".into()],
            login_values: vec![],
            token_page: None,
            settings: Self::Settings::describe(),
            // The owner wants it on the page for shorts only, so it has no start page and no search.
            features: Features::SHORTS | Features::CREATORS,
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
            _ => None,
        }
    }

    async fn shorts(cursor: Option<String>) -> Result<ShortPage> {
        let number = page_number(cursor)?;
        let path = format!("gifs/search?type=g&order=trending&count={COUNT}&page={number}");
        let page = get(&path).await?;
        let next = item::has_more(&page, number).then(|| (number + 1).to_string());
        Ok(ShortPage { items: item::shorts(&page)?, next })
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let page = get(&format!("gifs/{id}")).await?;
        item::video(id, &page)
    }

    async fn creator(id: String) -> Result<Creator> {
        let page = get(&creator_page(&id, 1)?).await?;
        item::about(id, &page)
    }

    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let number = page_number(cursor)?;
        let page = get(&creator_page(&id, number)?).await?;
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

fn page_number(cursor: Option<String>) -> Result<u32> {
    cursor.map_or(Ok(1), |cursor| cursor.parse().map_err(|_| Error::NotFound))
}

/// The newest first, because that is how subscriptions find new ones.
fn creator_page(name: &str, number: u32) -> Result<String> {
    if !is_name(name) {
        return Err(Error::NotFound);
    }
    Ok(format!("users/{name}/search?type=g&order=new&count={COUNT}&page={number}"))
}

/// Asks the API, with the token that it gives to every visitor.
async fn get(path: &str) -> Result<Value> {
    if let Some(token) = recall(TOKEN) {
        match ask(path, &token).await {
            // It has ended, or belongs to an address that the visitor had before.
            Err(Error::Request(RequestError::Status(401))) => log::debug!("needs a new token"),
            answer => return answer,
        }
    }
    let answer = Request::get(format!("{API}/auth/temporary")).send().await?;
    let answer: Value = serde_json::from_slice(&answer.body)?;
    let token = answer["token"].as_str().or_changed("no token")?;
    // It goes into a header.
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::SiteChanged("a token with strange characters".into()));
    }
    remember(TOKEN, token, TOKEN_SECONDS);
    ask(path, token).await
}

async fn ask(path: &str, token: &str) -> Result<Value> {
    let request = Request::get(format!("{API}/{path}"));
    let answer = request.header("Authorization", &format!("Bearer {token}")).send().await?;
    Ok(serde_json::from_slice(&answer.body)?)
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
    }
}
