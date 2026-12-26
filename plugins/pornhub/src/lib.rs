//! PornHub.

mod video;

use curiosa_plugin::*;

const SITE: &str = "https://www.pornhub.com";

struct PornHub;

impl Plugin for PornHub {
    fn info() -> Info {
        Info {
            id: "pornhub".into(),
            name: "PornHub".into(),
            site_hosts: vec!["www.pornhub.com".into()],
            media_hosts: vec!["*.phncdn.com".into()],
            features: Features::empty(),
            sorts: vec![],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        // Every language has a subdomain of its own.
        let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
        if host != "pornhub.com" && !host.ends_with(".pornhub.com") {
            return None;
        }
        let (_, id) = path.strip_prefix("view_video.php?")?.split_once("viewkey=")?;
        let id = id.split(['&', '#']).next()?;
        is_id(id).then(|| Link::Video(id.into()))
    }

    async fn video(id: String) -> Result<Video> {
        if !is_id(&id) {
            return Err(Error::NotFound);
        }
        let url = format!("{SITE}/view_video.php?viewkey={id}");
        let page = page(&url).await?;
        let settings = video::settings(&page)?;
        // The MP4 files are in a list of their own. If that fails, HLS can still work.
        let files = match video::files_url(&settings) {
            Some(url) => match Request::get(url).header("Referer", SITE).send().await {
                Ok(response) => response.text(),
                Err(error) => {
                    log(Level::Warn, &format!("no MP4 files: {error:?}"));
                    String::new()
                }
            },
            None => String::new(),
        };
        video::video(id, url, &settings, &files)
    }
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Fetches a page, and recognises the ones that the site shows instead.
async fn page(url: &str) -> Result<String> {
    let page = Request::get(url).send().await?.text();
    refused(&page).map_or(Ok(page), |block| Err(Error::Blocked(block)))
}

fn refused(page: &str) -> Option<Block> {
    // Computes a cookie in JavaScript, and then reloads.
    if page.contains("RNKEY") || page.contains(r#"onload="go()""#) {
        return Some(Block::Challenge);
    }
    page.contains("sfw-page").then_some(Block::SafeForWorkOnly)
}

curiosa_plugin::export!(PornHub);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_addresses() {
        let id = |url| match PornHub::parse_url(url) {
            Some(Link::Video(id)) => Some(id),
            _ => None,
        };
        let found = Some("ph5f0c1a2b3d4e5".to_owned());
        assert_eq!(id("https://www.pornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5"), found);
        assert_eq!(
            id("https://de.pornhub.com/view_video.php?a=b&viewkey=ph5f0c1a2b3d4e5&c"),
            found
        );
        assert_eq!(id("https://notpornhub.com/view_video.php?viewkey=ph5f0c1a2b3d4e5"), None);
        assert_eq!(id("https://www.pornhub.com/view_video.php?viewkey="), None);
        assert_eq!(id("https://www.pornhub.com/"), None);
    }

    #[test]
    fn says_why_there_is_no_page() {
        assert_eq!(refused(r#"<body onload="go()">"#), Some(Block::Challenge));
        assert_eq!(refused(r#"<body class="sfw-page">"#), Some(Block::SafeForWorkOnly));
        assert_eq!(refused("<body>"), None);
    }
}
