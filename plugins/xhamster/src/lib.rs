//! xHamster.

mod scramble;
mod video;

use curiosa_plugin::*;
use serde_json::Value;

const SITE: &str = "https://xhamster.com";

struct XHamster;

impl Plugin for XHamster {
    fn info() -> Info {
        Info {
            id: "xhamster".into(),
            name: "xHamster".into(),
            site_hosts: vec!["xhamster.com".into()],
            media_hosts: vec!["*.xhcdn.com".into()],
            features: Features::empty(),
            sorts: vec![],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        // Every language has a subdomain of its own.
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if host != "xhamster.com" && !host.ends_with(".xhamster.com") {
            return None;
        }
        let id = path.strip_prefix("videos/")?.split(['?', '#']).next()?;
        is_id(id).then(|| Link::Video(id.into()))
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let url = format!("{SITE}/videos/{id}");
        video::video(id, url.clone(), &page(&url).await?)
    }
}

/// The last part of a video's address, usually with the title in it.
fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

/// Fetches a page. Everything on it is also in one large JSON object.
async fn page(url: &str) -> Result<Value> {
    initials(&Request::get(url).send().await?.text())
}

fn initials(page: &str) -> Result<Value> {
    if page.contains(r#""isAgeVerificationRequired":true"#)
        && !page.contains(r#""isAgeVerified":true"#)
    {
        return Err(Error::Blocked(Block::AgeCheck));
    }
    let (_, json) = page.split_once("window.initials").or_changed("no window.initials")?;
    let (_, json) = json.split_once('=').or_changed("no value in window.initials")?;
    let mut values = serde_json::Deserializer::from_str(json).into_iter();
    Ok(values.next().or_changed("window.initials is empty")??)
}

curiosa_plugin::export!(XHamster);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_addresses() {
        let id = |url| match XHamster::parse_url(url) {
            Some(Link::Video(id)) => Some(id),
            _ => None,
        };
        assert_eq!(
            id("https://xhamster.com/videos/a-title-xhAb12?x").as_deref(),
            Some("a-title-xhAb12")
        );
        assert_eq!(id("https://de.xhamster.com/videos/xhAb12").as_deref(), Some("xhAb12"));
        assert_eq!(id("https://xhamster.com/videos/a/b"), None);
        assert_eq!(id("https://notxhamster.com/videos/xhAb12"), None);
    }

    #[test]
    fn notices_the_age_check() {
        let page = r#"window.initials={"isAgeVerified":false,"isAgeVerificationRequired":true};"#;
        assert_eq!(initials(page), Err(Error::Blocked(Block::AgeCheck)));
        let page = r#"window.initials={"isAgeVerified":true,"isAgeVerificationRequired":true};"#;
        assert!(initials(page).is_ok());
    }
}
