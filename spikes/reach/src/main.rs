//! Finds out what it takes to get a video from a site. Throwaway: see "Reach both sites" in the
//! roadmap.
//!
//! ```sh
//! cargo run -- pornhub|xhamster [search terms]
//! ```
//!
//! It searches, opens the first video, and tries its streams. Everything it finds goes to stderr,
//! the pages to `pages/`, and the address of the best stream to stdout.

mod pornhub;
mod xhamster;

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use wreq::Client;
use wreq::header::{RANGE, REFERER};
use wreq_util::Emulation;

/// One way to get a video.
#[derive(Debug, PartialEq)]
pub struct Stream {
    /// `hls` or `mp4`.
    pub kind: &'static str,
    /// Such as `1080`. For HLS this can also be a list.
    pub quality: String,
    /// The codec, if the address tells.
    pub codec: Option<&'static str>,
    pub url: String,
}

impl Stream {
    pub fn new(quality: impl Into<String>, url: &str) -> Self {
        let path = url.split('?').next().unwrap_or(url);
        let kind = if path.contains(".m3u8") { "hls" } else { "mp4" };
        let codec = ["av1", "h265", "h264"].into_iter().find(|codec| url.contains(codec));
        Self { kind, quality: quality.into(), codec, url: url.into() }
    }

    fn height(&self) -> u32 {
        let numbers = self.quality.split(|c: char| !c.is_ascii_digit());
        numbers.filter_map(|number| number.parse().ok()).max().unwrap_or(0)
    }
}

/// Fetches a page and keeps a copy.
pub async fn page(client: &Client, url: &str, name: &str) -> Result<String> {
    let response = client.get(url).send().await.with_context(|| format!("fetching {url}"))?;
    let (status, version) = (response.status(), response.version());
    let address = response.uri().to_string();
    let cookies: Vec<_> = response.cookies().map(|cookie| cookie.name().to_owned()).collect();
    let text = response.text().await?;
    eprintln!("{name}: {status} {version:?}, {} KB, from {address}", text.len() / 1024);
    eprintln!("  cookies set: {}", cookies.join(", "));

    std::fs::create_dir_all("pages")?;
    std::fs::write(Path::new("pages").join(format!("{name}.html")), &text)?;
    if !status.is_success() {
        bail!("{name}: the site answered {status}");
    }
    Ok(text)
}

/// Shows whether a server gives us data, and what kind.
async fn try_stream(client: &Client, stream: &Stream, referer: Option<&str>) -> Result<()> {
    let mut request = client.get(&stream.url).header(RANGE, "bytes=0-1023");
    if let Some(referer) = referer {
        request = request.header(REFERER, referer);
    }
    let response = request.send().await?;
    let kind = response.headers().get("content-type").cloned();
    eprintln!("  wreq, referer {}: {} {kind:?}", referer.is_some(), response.status());
    if stream.kind == "hls" && response.status().is_success() {
        for line in response.text().await?.lines().filter(|line| line.starts_with("#EXT-X-STR")) {
            eprintln!("    {line}");
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let site = args.next().context("which site? pornhub or xhamster")?;
    let terms: Vec<_> = args.collect();
    let terms = if terms.is_empty() { "massage".into() } else { terms.join("+") };
    let client = Client::builder()
        .emulation(Emulation::Chrome149)
        .cookie_store(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()?;

    let (referer, mut streams) = match site.as_str() {
        "pornhub" => pornhub::streams(&client, &terms).await?,
        "xhamster" => xhamster::streams(&client, &terms).await?,
        _ => bail!("unknown site: {site}"),
    };
    streams.sort_by_key(|stream| stream.height());
    for stream in &streams {
        eprintln!("{} {} {:?}", stream.kind, stream.quality, stream.codec);
        for referer in [None, Some(referer.as_str())] {
            if let Err(error) = try_stream(&client, stream, referer).await {
                eprintln!("  {error:#}");
            }
        }
    }
    println!("{}", streams.last().context("no streams")?.url);
    Ok(())
}
