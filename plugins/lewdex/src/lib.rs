//! Lewdex, a library of someone's own videos on their own server. It has a JSON API for other apps.

mod address;
mod item;

use address::Creator as Name;
use curiosa_plugin::*;
use serde_json::{Value, json};

struct Lewdex;

/// What someone sets for this plugin.
#[derive(Settings)]
struct Options {
    /// The address of your Lewdex server.
    server: Server,
}

impl Plugin for Lewdex {
    type Settings = Options;

    fn info() -> Info {
        Info {
            id: "lewdex".into(),
            name: "Lewdex".into(),
            version: 3,
            // Only the server from the settings.
            site_hosts: vec![],
            media_hosts: vec![],
            login_values: vec![],
            login_addresses: vec![],
            token_page: Some("/account".into()),
            settings: Self::Settings::describe(),
            features: Features::RECOMMENDED
                | Features::NEWEST
                | Features::SEARCH
                | Features::CREATORS
                | Features::MIN_DURATION
                | Features::MAX_DURATION
                | Features::UPLOADED_AFTER
                | Features::MIN_HEIGHT
                | Features::ACCOUNT
                | Features::FAVOURITES
                | Features::NEEDS_ACCOUNT
                | Features::MEDIA_LOGIN
                | Features::REPORT_WATCHED
                | Features::SET_FAVOURITE
                | Features::LIBRARY_SIZE,
            sorts: vec![Sort::Relevance, Sort::Newest, Sort::Longest],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        address::parse(&server(), url)
    }

    async fn home(section: HomeSection, cursor: Option<String>) -> Result<VideoPage> {
        let path = match section {
            // The newest videos if it knows too little.
            HomeSection::Recommended => "for-you?kind=video".to_owned(),
            HomeSection::Newest => format!("search?q=&kind=video{NEWEST}"),
            // The server has no list of them.
            HomeSection::Popular => return Err(Error::Unsupported),
        };
        list(path + &after(cursor)?).await
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        let query = search_query(&query);
        list(format!("search?{query}{}", after(cursor)?)).await
    }

    async fn video(id: String) -> Result<Video> {
        let page = get(&address::item(&id)?).await?;
        item::video(id, &server(), &page)
    }

    async fn creator(id: String) -> Result<Creator> {
        let name = Name::from_id(&id)?;
        // There is no page for them, but this has the number of videos.
        let found = get(&format!("search?{}&kind=video", name.filter())).await?;
        let videos = found["total"].as_u64().or_changed("no number of videos")?;
        if videos == 0 {
            return Err(Error::NotFound);
        }
        Ok(Creator {
            url: format!("{}/search?{}", server(), name.filter()),
            item: CreatorItem { id, name: name.name, avatar: None, ai: false },
            description: None,
            videos: videos.try_into().ok(),
            subscribers: None,
        })
    }

    /// By when they were added, because that is how subscriptions find new ones.
    async fn creator_videos(id: String, cursor: Option<String>) -> Result<VideoPage> {
        let filter = Name::from_id(&id)?.filter();
        list(format!("search?{filter}&kind=video{NEWEST}{}", after(cursor)?)).await
    }

    async fn account() -> Result<Account> {
        let me = get("me").await?;
        let name = me["username"].as_str().or_changed("no name")?;
        check_age().await?;
        Ok(Account { name: name.into(), premium: false })
    }

    /// What they like. The server sends all of them at once.
    async fn favourites(cursor: Option<String>) -> Result<VideoPage> {
        list(format!("liked?{}", after(cursor)?)).await
    }

    async fn library_size() -> Result<u64> {
        let found = get(&format!("search?q=&kind=video{NEWEST}")).await?;
        found["total"].as_u64().or_changed("no number of videos")
    }

    /// The server decides what counts as watched, and where to carry on.
    async fn report_watched(video: String, position: u32, duration: Option<u32>) -> Result<()> {
        // It compares the two, so one alone says nothing.
        let Some(duration) = duration else { return Ok(()) };
        post("watch", &video, json!({ "position": position, "duration": duration })).await
    }

    async fn set_favourite(video: String, favourite: bool) -> Result<()> {
        post("rating", &video, json!({ "vote": if favourite { "like" } else { "none" } })).await
    }
}

fn search_query(query: &Query) -> String {
    let sort = match query.sort {
        Some(Sort::Newest) => NEWEST,
        Some(Sort::Longest) => "&sort=duration&dir=desc",
        _ => "",
    };
    let mut text = format!("q={}&kind=video{sort}", encode(&query.text));
    // It compares the shorter side, as we do.
    for (name, value) in [
        ("min_duration", query.min_duration),
        ("max_duration", query.max_duration),
        ("min_height", query.min_height),
    ] {
        if let Some(value) = value {
            text += &format!("&{name}={value}");
        }
    }
    let after = query.uploaded_after.and_then(|after| after.try_into().ok());
    if let Some(after) = after.and_then(|after| jiff::Timestamp::from_second(after).ok()) {
        text += &format!("&added_since={}", encode(&after.to_string()));
    }
    text
}

/// Lewdex 0.3.0 can't find videos by their ID yet. Its answer looks as if they were gone, and the
/// version didn't change with that. But newer servers refuse a filter that makes no sense.
async fn check_age() -> Result<()> {
    match get("search?q=a&min_duration=x").await {
        Err(Error::Request(RequestError::Status(400))) => Ok(()),
        Ok(_) => Err(Error::ServerTooOld),
        Err(error) => Err(error),
    }
}

const NEWEST: &str = "&sort=added&dir=desc";

fn server() -> String {
    Lewdex::settings().server.to_string()
}

/// Our cursors are the server's with this in front, so that we notice any others.
const AFTER: &str = "after:";

fn after(cursor: Option<String>) -> Result<String> {
    let Some(cursor) = cursor else { return Ok(String::new()) };
    let after = cursor.strip_prefix(AFTER).filter(|after| !after.is_empty());
    Ok(format!("&after={}", encode(after.ok_or(Error::NotFound)?)))
}

async fn get(path: &str) -> Result<Value> {
    let response = send(Request::get(format!("{}/api/v1/{path}", server()))).await?;
    Ok(serde_json::from_slice(&response.body)?)
}

/// Says something about a video.
async fn post(path: &str, video: &str, mut body: Value) -> Result<()> {
    // The path in the API is only checked here, because JSON needs no encoding.
    address::item(video)?;
    let key = if address::is_servers(video) { "id" } else { "path" };
    body[key] = video.into();
    let url = format!("{}/api/v1/{path}", server());
    send(Request::post_json(url, &body)).await.map(drop)
}

async fn send(request: Request) -> Result<Response> {
    let response = request.send_any().await?;
    match response.status {
        200..=299 => Ok(response),
        // No token, or one that has ended.
        401 => Err(Error::LoginRequired),
        404 => Err(Error::NotFound),
        status => Err(RequestError::Status(status).into()),
    }
}

async fn list(path: String) -> Result<VideoPage> {
    let page = get(&path).await?;
    if page["restarted"] == true {
        log::info!("the recommendations have changed, so they start again");
    }
    let next = page["next"].as_str().map(|next| format!("{AFTER}{next}"));
    Ok(VideoPage { items: item::rows(&server(), &page["items"])?, next })
}

curiosa_plugin::export!(Lewdex);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_what_was_searched() {
        let query = Query {
            text: "a & b".into(),
            sort: Some(Sort::Longest),
            min_duration: Some(600),
            max_duration: Some(1200),
            uploaded_after: Some(1_800_000_000),
            min_height: Some(1080),
            filters: vec![],
        };
        let expected = "q=a+%26+b&kind=video&sort=duration&dir=desc&min_duration=600\
                        &max_duration=1200&min_height=1080&added_since=2027-01-15T08%3A00%3A00Z";
        assert_eq!(search_query(&query), expected);
    }

    #[test]
    fn cursors_are_ours() {
        assert_eq!(after(None).unwrap(), "");
        assert_eq!(after(Some("after:a&b".into())).unwrap(), "&after=a%26b");
        assert!(after(Some("a".into())).is_err() && after(Some("after:".into())).is_err());
    }
}
