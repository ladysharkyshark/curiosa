use curiosa_plugin::*;
use scraper::Html;

use crate::list::{all, count, creator_id, first, has_ai_icon, ids, text};
use crate::{SITE, page};

/// Where someone's videos are, newest first, and the list on that page.
pub fn videos_page(id: &str, page: u32) -> Result<(String, &'static str)> {
    let id = creator_id(&format!("/{id}")).filter(|valid| valid == id).ok_or(Error::NotFound)?;
    let (path, list) = match id.split_once('/') {
        // The newest come first by themselves. Asking for that costs a redirect to this address.
        Some(("model", _)) => ("videos", "#mostRecentVideosSection"),
        Some(("pornstar", _)) => ("videos/upload?o=mr", "#moreData"),
        Some(("channels", _)) => ("videos", "#showAllChanelVideos"),
        // The site has no single list of an ordinary user's videos.
        _ => return Err(Error::Unsupported),
    };
    // The site's own links to the first page have no number, and one seems to cost a redirect.
    let end = match (page, path.contains('?')) {
        (1, _) => String::new(),
        (_, true) => format!("&page={page}"),
        (_, false) => format!("?page={page}"),
    };
    Ok((format!("{SITE}/{id}/{path}{end}"), list))
}

pub async fn creator(id: String) -> Result<Creator> {
    if creator_id(&format!("/{id}")).as_ref() != Some(&id) {
        return Err(Error::NotFound);
    }
    let url = format!("{SITE}/{id}");
    read(id, url.clone(), &page(&url).await?)
}

/// Whose list of videos this is, if the site says that they were generated using AI.
pub fn marked_as_ai(page: &Html, id: String) -> Option<CreatorItem> {
    let page = page.root_element();
    let name = first(page, "h1").filter(|_| has_ai_icon(page, "h1")).and_then(text)?;
    Some(CreatorItem { id, name, avatar: None, ai: true })
}

fn read(id: String, url: String, page: &str) -> Result<Creator> {
    let page = Html::parse_document(page);
    let page = page.root_element();
    let name = first(page, "#topProfileHeader .profileUserName a, .topProfileHeader h1, h1");
    let name = name.and_then(text).ok_or_else(|| {
        log::debug!("no name of a creator on the page, only {}", ids(page));
        Error::SiteChanged("no name".into())
    })?;
    let boxed = all(page, ".infoBox[data-title]").into_iter().filter_map(|b| b.attr("data-title"));
    let boxed = boxed.filter_map(|text| text.strip_prefix("Subscribers:")).next();
    // Of channels: the number, then what it counts.
    let stat = |name: &str| {
        let stats = all(page, "#stats .info").into_iter().filter_map(text);
        stats.filter_map(|stat| count(stat.strip_suffix(name)?)).next()
    };
    let about = first(page, ".aboutMeSection > div:not(.title), .cdescriptions p, .aboutMeText");
    Ok(Creator {
        item: CreatorItem {
            id,
            name,
            avatar: first(page, "#getAvatar").and_then(|image| image.attr("src")).map(Into::into),
            ai: has_ai_icon(page, "h1"),
        },
        url,
        // The site escapes these twice.
        description: about
            .and_then(text)
            .and_then(|text| self::text(Html::parse_fragment(&text).root_element())),
        videos: stat("VIDEOS").and_then(|videos| videos.try_into().ok()),
        subscribers: boxed.and_then(count).or_else(|| stat("SUBSCRIBERS")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_model() {
        let page = include_str!("../tests/model.html");
        let creator = read("model/a".into(), "u".into(), page).unwrap();
        assert_eq!(creator.item.name, "Sample Name 1");
        assert!(creator.item.avatar.unwrap().ends_with("200x200.jpg"));
        assert_eq!(creator.description.as_deref(), Some("Sample about text."));
        assert_eq!((creator.videos, creator.subscribers), (None, Some(865_348)));
    }

    #[test]
    fn reads_a_channel() {
        let page = include_str!("../tests/channel.html");
        let creator = read("channels/a".into(), "u".into(), page).unwrap();
        assert_eq!(creator.item.name, "Sample Channel 1");
        assert_eq!(creator.description.as_deref(), Some("Don't miss this sample description."));
        assert_eq!((creator.videos, creator.subscribers), (Some(552), Some(751_585)));
    }

    #[test]
    fn knows_creators_made_with_ai() {
        let page = include_str!("../tests/channel.html");
        let icon = r#"<h1><i class="ph-icon-ai tooltipTrig"></i>"#;
        for (page, ai) in [(page.to_owned(), false), (page.replace("<h1>", icon), true)] {
            assert_eq!(read("channels/a".into(), "u".into(), &page).unwrap().item.ai, ai);
            let marked = marked_as_ai(&Html::parse_document(&page), "channels/a".into());
            assert_eq!(marked.map(|who| who.name), ai.then(|| "Sample Channel 1".into()));
        }
    }

    #[test]
    fn finds_their_videos() {
        let (url, _) = videos_page("model/a", 2).unwrap();
        assert_eq!(url, "https://www.pornhub.com/model/a/videos?page=2");
        let (url, _) = videos_page("model/a", 1).unwrap();
        assert_eq!(url, "https://www.pornhub.com/model/a/videos");
        let (url, _) = videos_page("channels/a", 2).unwrap();
        assert_eq!(url, "https://www.pornhub.com/channels/a/videos?page=2");
        assert_eq!(videos_page("users/a", 1), Err(Error::Unsupported));
        assert_eq!(videos_page("model/a/../b", 1), Err(Error::NotFound));
    }
}
