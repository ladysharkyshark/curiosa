//! A plugin that misbehaves on request: the search text says how.

use curiosa_plugin::*;
use futures_util::future::join;

const SITE: &str = "https://www.example.com";

struct Test;

/// The ID, the version, and more hosts for the site and for media. Tests write something else of the
/// same length into the compiled file, so that one build is enough for many plugins.
static ABOUT: [u8; 128] = *b"about this plugin:test|1|||\
    .....................................................................................................";

#[derive(Settings)]
struct Options {
    loud: bool,
    #[setting(name = "Per page", default = 24, min = 10, max = 100)]
    per_page: u32,
    greeting: String,
    order: Order,
}

#[derive(Choice, Clone, Debug, Default, PartialEq)]
enum Order {
    #[default]
    Newest,
    MostViewed,
}

/// Only for plugins with the ID `server`.
#[derive(Settings)]
struct ServerOptions {
    /// Where it is.
    server: Server,
}

/// Gets lost if every call has an instance of its own.
static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Plugin for Test {
    type Settings = Options;

    fn info() -> Info {
        // Otherwise the compiler would only keep the parts.
        let about = std::hint::black_box(&ABOUT);
        let about = str::from_utf8(about).unwrap().split_once(':').unwrap().1;
        let parts: Vec<_> = about.split('|').collect();
        let hosts = |host: &str, more: &str| {
            let host = if parts[0] == "server" { "" } else { host };
            [host, more].into_iter().filter(|host| !host.is_empty()).map(Into::into).collect()
        };
        let mut settings = Self::Settings::describe();
        let has_server = parts[0] == "server";
        if has_server {
            settings.extend(ServerOptions::describe());
        }
        Info {
            id: parts[0].into(),
            name: "Test".into(),
            version: parts[1].parse().unwrap(),
            site_hosts: hosts("www.example.com", parts[2]),
            media_hosts: hosts("*.examplecdn.com", parts[3]),
            login_values: vec!["user".into()],
            login_addresses: vec![],
            token_page: has_server.then(|| "/tokens".into()),
            settings,
            features: Features::SEARCH
                | Features::ACCOUNT
                | Features::SUBSCRIPTIONS
                | if has_server {
                    Features::MEDIA_LOGIN
                        | Features::REPORT_WATCHED
                        | Features::REPORT_VIEW
                        | Features::SET_LIKED
                        | Features::SET_SUBSCRIBED
                } else {
                    Features::empty()
                },
            sorts: vec![],
            filters: vec![],
        }
    }

    fn parse_url(url: &str) -> Option<Link> {
        Some(Link::Video(url.strip_prefix(SITE)?.strip_prefix("/watch/")?.into()))
    }

    async fn search(query: Query, cursor: Option<String>) -> Result<VideoPage> {
        let mut row = VideoItem::new("1", "");
        match query.text.as_str() {
            "count calls" => {
                let calls = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                row.title = calls.to_string();
            }
            "loop" => loop {
                std::hint::black_box(0);
            },
            "memory" => {
                let mut memory = Vec::new();
                loop {
                    memory.push(vec![1u8; 1 << 20]);
                }
            }
            "log" => {
                log::trace!("too much");
                log::debug!("two\nlines");
                log::warn!("a warning");
                log::warn!(target: "html5ever", "from a parser");
            }
            "log forever" => (0..2000).for_each(|number| log::debug!("{number}")),
            "panic" => panic!("on purpose"),
            "error" => return Err(Error::Blocked(Block::AgeCheck)),
            "two at once" => {
                let (first, second) =
                    join(Request::get(SITE).send(), Request::get(SITE).send()).await;
                row.title = first?.text() + &second?.text();
            }
            "many" => {
                for _ in 0..100 {
                    Request::get(SITE).send().await?;
                }
            }
            "cookie" => {
                Request::get(SITE).header("Cookie", "a=b").send().await?;
            }
            "remember" => remember("token", "a value", 60),
            "remember briefly" => remember("token", "a value", 0),
            "remember too much" => remember("token", &"a".repeat(9000), 60),
            "recall" => row.title = recall("token").unwrap_or_default(),
            "set cookie" => set_cookie(SITE, "a", "b")?,
            "set cookie elsewhere" => set_cookie("https://evil.test/", "a", "b")?,
            "set cookie attribute" => set_cookie(SITE, "a", "b; Domain=test")?,
            "leak" => {
                row.thumbnail = Some("https://evil.test/?secret".into());
                row.preview = Some("https://a.examplecdn.com/fine".into());
            }
            "headers" => {
                let response = Request::get(SITE).send().await?;
                row.title = response.headers.into_iter().map(|header| header.name).collect();
            }
            "settings" => {
                let Options { loud, per_page, greeting, order } = Self::settings();
                row.title = format!("{loud} {per_page} {greeting:?} {order:?}");
            }
            "server" => {
                let address = ServerOptions::read().server;
                row.title = Request::get(format!("{address}/a")).send().await?.text();
                row.thumbnail = Some(format!("{address}/a.png"));
                row.preview = Some("https://192.0.2.99/a.mp4".into());
            }
            "authorization" => {
                let address = ServerOptions::read().server;
                Request::get(format!("{address}")).header("Authorization", "a").send().await?;
            }
            url => row.title = Request::get(url).send().await?.url,
        }
        Ok(VideoPage { items: vec![row], next: cursor })
    }

    /// Repeats what it can see of the login.
    async fn account() -> Result<Account> {
        if Self::info().id == "server" {
            let address = ServerOptions::read().server;
            let answer = Request::get(format!("{address}/me")).send_any().await?;
            if answer.status == 401 {
                return Err(Error::LoginRequired);
            }
            return Ok(Account { name: answer.text(), premium: logged_in() });
        }
        let page = Request::get(SITE.to_owned() + "/account").send().await?.text();
        if page == "nobody" {
            return Err(Error::LoginRequired);
        }
        let seen = [login_value("user"), login_value("session")];
        log::debug!("{seen:?}");
        let anonymous = Request::get(SITE.to_owned() + "/account").without_login().send().await?;
        let anonymous = anonymous.text();
        let name = format!("{page} {} {seen:?} {anonymous}", logged_in());
        Ok(Account { name, premium: false })
    }

    async fn subscriptions(cursor: Option<String>) -> Result<CreatorPage> {
        let creator =
            |id: &str| CreatorItem { id: id.into(), name: id.into(), avatar: None, ai: false };
        Ok(match cursor.as_deref() {
            None => CreatorPage {
                items: vec![creator("a"), creator("b")],
                next: Some("2".into()),
                missing: vec![],
            },
            _ => CreatorPage {
                items: vec![creator("b"), creator("c")],
                next: None,
                missing: vec!["channels".into()],
            },
        })
    }

    async fn report_watched(video: String, position: u32, duration: Option<u32>) -> Result<()> {
        let address = ServerOptions::read().server;
        let what = format!("{video}={position}/{}", duration.unwrap_or(0));
        Request::get(format!("{address}/a?watched-{what}")).send().await.map(drop)
    }

    async fn report_view(video: String, ticket: Option<String>) -> Result<()> {
        let address = ServerOptions::read().server;
        let ticket = ticket.unwrap_or_default();
        Request::get(format!("{address}/a?view-{video}={ticket}")).send().await.map(drop)
    }

    async fn set_liked(video: String, liked: bool) -> Result<()> {
        let address = ServerOptions::read().server;
        Request::get(format!("{address}/a?like-{video}={liked}")).send().await.map(drop)
    }

    async fn set_subscribed(target: FollowTarget, subscribed: bool) -> Result<()> {
        let what = match target {
            FollowTarget::Creator(id) => format!("follow-{id}"),
            FollowTarget::Niche(id) => format!("niche-{id}"),
        };
        let address = ServerOptions::read().server;
        Request::get(format!("{address}/a?{what}={subscribed}")).send().await.map(drop)
    }

    async fn video(_: String) -> Result<Video> {
        Err(Error::NotFound)
    }
}

curiosa_plugin::export!(Test);
