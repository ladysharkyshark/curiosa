//! Finds out what it takes to get a video from a site. Throwaway: see "Reach both sites" in the
//! roadmap.
//!
//! ```sh
//! cargo run -- pornhub|xhamster [search terms]
//! ```
//!
//! It searches, opens the first video, and tries its streams. Everything it finds goes to stderr,
//! the pages to `pages/`, and the address of the best stream and its `Referer` to stdout.

mod pornhub;
mod xhamster;

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use wreq::Client;
use wreq::header::{LOCATION, RANGE, REFERER};
use wreq::redirect::Policy;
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
        let codec =
            ["av1", "h265", "h264"].into_iter().find(|codec| path.contains(&format!(".{codec}.")));
        Self { kind, quality: quality.into(), codec, url: url.into() }
    }

    /// Higher is better. AV1 comes first, because the hardware decoder loses frames of xHamster's
    /// H.264 in HLS.
    fn rank(&self) -> (bool, u32) {
        (self.codec == Some("av1"), self.height())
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
    let location = response.headers().get(LOCATION).cloned();
    let text = response.text().await?;
    eprintln!("{name}: {status} {version:?}, {} KB, from {address}", text.len() / 1024);
    eprintln!("  cookies set: {}", cookies.join(", "));
    if let Some(location) = location.as_ref().and_then(|location| location.to_str().ok()) {
        eprintln!("  redirects to {}", location.split('?').next().unwrap_or(location));
    }

    std::fs::create_dir_all("pages")?;
    std::fs::write(Path::new("pages").join(format!("{name}.html")), &text)?;
    if !status.is_success() {
        bail!("{name}: the site answered {status}");
    }
    Ok(text)
}

/// The first address in a playlist, which can be relative to the playlist's own.
fn first_entry(playlist: &str, address: &str) -> Option<String> {
    let entry = playlist.lines().find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let (scheme, rest) = address.split('?').next()?.split_once("://")?;
    Some(if entry.starts_with("http") {
        entry.into()
    } else if entry.starts_with("//") {
        format!("{scheme}:{entry}")
    } else if entry.starts_with('/') {
        format!("{scheme}://{}{entry}", rest.split('/').next()?)
    } else {
        format!("{scheme}://{}/{entry}", rest.rsplit_once('/')?.0)
    })
}

/// Follows a playlist to its first segment, as a server can give us only the playlists.
async fn try_segment(
    client: &Client,
    playlist: String,
    address: String,
    referer: Option<&str>,
) -> Result<()> {
    let get = |url: &str| {
        let request = client.get(url).redirect(Policy::limited(5));
        if let Some(referer) = referer { request.header(REFERER, referer) } else { request }
    };
    let (mut playlist, mut address) = (playlist, address);
    if playlist.contains("#EXT-X-STREAM-INF") {
        let url = first_entry(&playlist, &address).context("the master playlist is empty")?;
        let response = get(&url).send().await?;
        eprintln!("    media playlist: {}", response.status());
        address = response.uri().to_string();
        playlist = response.text().await?;
    }
    let segment = first_entry(&playlist, &address).context("no segments")?;
    let response = get(&segment).header(RANGE, "bytes=0-1023").send().await?;
    let kind = response.headers().get("content-type").cloned();
    eprintln!("    first segment: {} {kind:?}", response.status());
    Ok(())
}

/// Shows whether a server gives us data, and what kind.
async fn try_stream(client: &Client, stream: &Stream, referer: Option<&str>) -> Result<()> {
    let request = client.get(&stream.url).redirect(Policy::limited(5));
    let mut request = request.header(RANGE, "bytes=0-1023");
    if let Some(referer) = referer {
        request = request.header(REFERER, referer);
    }
    let response = request.send().await?;
    let kind = response.headers().get("content-type").cloned();
    eprintln!("  wreq, referer {}: {} {kind:?}", referer.is_some(), response.status());
    if stream.kind == "hls" && response.status().is_success() {
        let address = response.uri().to_string();
        let playlist = response.text().await?;
        for line in playlist.lines().filter(|line| line.starts_with("#EXT-X-STR")) {
            eprintln!("    {line}");
        }
        try_segment(client, playlist, address, referer).await?;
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
    streams.sort_by_key(|stream| stream.rank());
    let list = streams.iter().map(|stream| {
        format!("{} {} {:?} {}\n", stream.kind, stream.quality, stream.codec, stream.url)
    });
    std::fs::write(format!("pages/{site}.streams"), list.collect::<String>())?;
    for stream in &streams {
        eprintln!("{} {} {:?}", stream.kind, stream.quality, stream.codec);
        for referer in [None, Some(referer.as_str())] {
            if let Err(error) = try_stream(&client, stream, referer).await {
                eprintln!("  {error:#}");
            }
        }
    }
    println!("{}\n{referer}", streams.last().context("no streams")?.url);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_playlist_entries() {
        let entry =
            |entry: &str| first_entry(&format!("#EXTM3U\n{entry}\n"), "https://a/b/c.m3u8?d=/e");
        assert_eq!(entry("1.ts?f").unwrap(), "https://a/b/1.ts?f");
        assert_eq!(entry("/1.ts").unwrap(), "https://a/1.ts");
        assert_eq!(entry("//z/1.ts").unwrap(), "https://z/1.ts");
        assert_eq!(entry("https://z/1.ts").unwrap(), "https://z/1.ts");
    }
}
