use curiosa_plugin::*;
use scraper::Html;

use crate::list::{self, all, count, creator_id, first, has_ai_icon, ids, text};
use crate::{SITE, page};

/// Where someone's videos are, newest first, and the list on that page.
pub fn videos_page(id: &str, page: u32) -> Result<(String, &'static str)> {
    let id = creator_id(&format!("/{id}")).filter(|valid| valid == id).ok_or(Error::NotFound)?;
    let (path, list) = match id.split_once('/') {
        // The newest come first by themselves. Asking for that costs a redirect to this address.
        Some(("model", _)) => ("videos", "#mostRecentVideosSection"),
        Some(("pornstar", _)) => ("videos/upload?o=mr", "#moreData"),
        Some(("channels", _)) => ("videos", "#showAllChanelVideos"),
        // `/videos` only has a few of them, among favorites and what they watched.
        Some(("users", _)) => ("videos/public", "ul#moreData"),
        _ => return Err(Error::NotFound),
    };
    // The site's own links to the first page have no number, and one seems to cost a redirect.
    let end = match (page, path.contains('?')) {
        (1, _) => String::new(),
        (_, true) => format!("&page={page}"),
        (_, false) => format!("?page={page}"),
    };
    Ok((format!("{SITE}/{id}/{path}{end}"), list))
}

/// Reads what is at the address from [`videos_page`].
pub fn videos(
    id: String,
    number: u32,
    page: &str,
    list: &str,
    now: Timestamp,
) -> Result<VideoPage> {
    let page = Html::parse_document(page);
    // An ordinary user without videos has a sentence instead of the list.
    if id.starts_with("users/") {
        let root = page.root_element();
        if first(root, list).is_none() && first(root, "p.empty").is_some() {
            return Ok(VideoPage { items: vec![], next: None });
        }
    }
    let (mut items, more) = list::videos(&page, list, now)?;
    let more = more || number < list::button_pages(&page, "/videos/public/ajax");
    // The cards of a channel don't say whose they are, and so not that they are AI either.
    let whose = marked_as_ai(&page, id);
    for item in items.iter_mut().filter(|item| item.creator.is_none()) {
        item.creator.clone_from(&whose);
    }
    Ok(VideoPage { items, next: more.then(|| (number + 1).to_string()) })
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
    // Of ordinary users. The whole word counts, because some have "videos watched".
    let shown = |word: &str| {
        let entries = all(page, ".subViewsInfoContainer li").into_iter();
        let part = |entry, class| first(entry, class).and_then(text);
        entries
            .filter(|entry| part(*entry, ".connections").as_deref() == Some(word))
            .find_map(|entry| count(&part(entry, ".number")?))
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
        videos: stat("VIDEOS")
            .or_else(|| shown("videos"))
            .and_then(|videos| videos.try_into().ok()),
        subscribers: boxed
            .and_then(count)
            .or_else(|| stat("SUBSCRIBERS"))
            .or_else(|| shown("subscribers")),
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
    fn reads_a_user() {
        let page = include_str!("../tests/user-videos.html");
        let creator = read("users/a".into(), "u".into(), page).unwrap();
        assert_eq!(creator.item.name, "Sample Name 5");
        assert!(creator.item.avatar.unwrap().ends_with("200x200.jpg"));
        assert_eq!(creator.description.as_deref(), Some("Sample about text."));
        assert_eq!((creator.videos, creator.subscribers), (Some(140), Some(12_345)));

        let watcher = page.replace(">videos<", ">videos watched<");
        assert_eq!(read("users/a".into(), "u".into(), &watcher).unwrap().videos, None);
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
    fn reads_the_videos_of_a_user() {
        let page = include_str!("../tests/user-videos.html");
        let read = |number| videos("users/a".into(), number, page, "ul#moreData", 0).unwrap();
        let first = read(1);
        let ids: Vec<_> = first.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["6b1d0c4e2f9a7", "ph5e0a1b2c3d4f6"], "without the menu's");
        let uploader = first.items[0].creator.as_ref().unwrap();
        assert_eq!(uploader.id, "channels/sample-channel-3");
        assert_eq!(first.next.as_deref(), Some("2"));
        // The button is on the last page too.
        assert_eq!(read(3).next, None);
    }

    #[test]
    fn reads_a_user_without_videos() {
        let read = |id: &str, page| videos(id.into(), 1, page, "ul#moreData", 0);
        let empty = r#"<p class="empty">There are no videos...</p>"#;
        assert_eq!(read("users/a", empty), Ok(VideoPage { items: vec![], next: None }));
        assert!(matches!(read("users/a", "<p>"), Err(Error::SiteChanged(_))));
    }

    #[test]
    fn finds_their_videos() {
        let (url, _) = videos_page("model/a", 2).unwrap();
        assert_eq!(url, "https://www.pornhub.com/model/a/videos?page=2");
        let (url, _) = videos_page("model/a", 1).unwrap();
        assert_eq!(url, "https://www.pornhub.com/model/a/videos");
        let (url, _) = videos_page("channels/a", 2).unwrap();
        assert_eq!(url, "https://www.pornhub.com/channels/a/videos?page=2");
        let (url, _) = videos_page("users/a", 1).unwrap();
        assert_eq!(url, "https://www.pornhub.com/users/a/videos/public");
        let (url, _) = videos_page("users/a", 2).unwrap();
        assert_eq!(url, "https://www.pornhub.com/users/a/videos/public?page=2");
        assert_eq!(videos_page("model/a/../b", 1), Err(Error::NotFound));
    }
}
