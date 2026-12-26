//! A plugin that misbehaves on request: the search text says how.

use curiosa_plugin::*;
use futures_util::future::join;

const SITE: &str = "https://www.example.com";

struct Test;

/// Gets lost if every call has an instance of its own.
static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Plugin for Test {
    fn info() -> Info {
        Info {
            id: "test".into(),
            name: "Test".into(),
            site_hosts: vec!["www.example.com".into()],
            media_hosts: vec!["*.examplecdn.com".into()],
            features: Features::SEARCH,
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
            url => row.title = Request::get(url).send().await?.url,
        }
        Ok(VideoPage { items: vec![row], next: cursor })
    }

    async fn video(_: String) -> Result<Video> {
        Err(Error::NotFound)
    }
}

curiosa_plugin::export!(Test);
