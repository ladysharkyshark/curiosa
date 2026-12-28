//! Some sites have a separate HLS playlist for each quality. Players only switch by themselves
//! between the qualities of one playlist, so this joins them.

use std::cmp::Reverse;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::future::join_all;
use url::Url;

use crate::hosts::Hosts;
use crate::http::{self, Cookies, Fetch, Request};
use crate::types::{Header, Method, Protocol, Quality, RequestError, Stream};

/// The video waits for this, and also works without it.
const MAX_WAIT: Duration = Duration::from_secs(4);

/// Players start with the first quality of a playlist. This one looks good, and starts quickly.
const FIRST_HEIGHT: u32 = 720;

/// Adds a stream with all qualities, if a site has them only in separate playlists. Its address is a
/// `data:` URI with the new playlist.
pub async fn add(fetch: &dyn Fetch, hosts: &Hosts, streams: &mut Vec<Stream>) {
    if streams.iter().any(|stream| stream.quality == Quality::Adaptive) {
        return;
    }
    let height = |stream: &Stream| match stream.quality {
        Quality::Height(height) => height,
        Quality::Adaptive => 0,
    };
    let mut parts: Vec<_> =
        streams.iter().filter(|stream| stream.protocol == Protocol::Hls).cloned().collect();
    parts.sort_by_key(|part| Reverse(height(part)));
    parts.sort_by_key(|part| height(part).abs_diff(FIRST_HEIGHT));
    parts.dedup_by_key(|part| height(part));
    // Only one codec and one set of headers can be right for all of them.
    let Some(first) = parts.first().cloned() else { return };
    parts.retain(|part| {
        let names = |stream: &Stream| -> Vec<_> {
            stream.headers.iter().map(|h| (h.name.clone(), h.value.clone())).collect()
        };
        part.codec == first.codec && names(part) == names(&first)
    });
    if parts.len() < 2 {
        return;
    }

    let playlists = parts.iter().map(|part| async move {
        let playlist = tokio::time::timeout(MAX_WAIT, playlist(fetch, hosts, part)).await;
        playlist.unwrap_or(Err(RequestError::TimedOut))
    });
    let mut entries = Vec::new();
    for result in join_all(playlists).await {
        match result {
            Ok((url, text)) => entries.extend(self::entries(&url, &text, hosts)),
            // It has the address, which can say what someone watches.
            Err(RequestError::NotAllowed(_)) => log::warn!("a playlist is on another host"),
            Err(error) => log::warn!("a playlist is missing for automatic quality: {error}"),
        }
    }
    if entries.len() < 2 {
        log::warn!("no automatic quality, because the playlists cannot be joined");
        return;
    }
    let playlist = format!("#EXTM3U\n{}", entries.concat());
    let playlist = BASE64_STANDARD.encode(playlist);
    streams.push(Stream {
        url: format!("data:application/vnd.apple.mpegurl;base64,{playlist}"),
        quality: Quality::Adaptive,
        ..first
    });
}

/// Gets the playlist of one quality, and its address after redirects.
async fn playlist(
    fetch: &dyn Fetch,
    hosts: &Hosts,
    stream: &Stream,
) -> Result<(Url, String), RequestError> {
    // The client has its own.
    let ours = |header: &&Header| !http::is_ours(&header.name);
    let request = Request {
        method: Method::Get,
        url: hosts.check(&stream.url)?,
        headers: stream.headers.iter().filter(ours).cloned().collect(),
        body: vec![],
        cookies: Cookies::default(),
    };
    let (url, response) = http::send(fetch, hosts, request).await?;
    match response.status {
        200..=299 => {
            let playlist = response.body.read(http::MAX_BODY).await?;
            Ok((url, String::from_utf8_lossy(&playlist).into_owned()))
        }
        status => Err(RequestError::Status(status)),
    }
}

/// The qualities in a playlist, with complete addresses. Empty if it has none, or something that
/// can't be moved to another playlist.
fn entries(url: &Url, playlist: &str, hosts: &Hosts) -> Vec<String> {
    let lines = playlist.lines().map(str::trim).filter(|line| !line.is_empty());
    let lines: Vec<_> = lines.collect();
    // Separate sound and subtitles have names, which could be the same in several playlists.
    let movable =
        |line: &&str| !line.starts_with("#EXT-X-MEDIA:") && !line.starts_with("#EXT-X-DEFINE:");
    if lines.first() != Some(&"#EXTM3U") || !lines.iter().all(movable) {
        return vec![];
    }
    let mut entries = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let address = lines[index + 1..].iter().find(|line| !line.starts_with('#'));
        let address = address.and_then(|address| url.join(address).ok());
        if let Some(address) = address.filter(|address| hosts.allow(address)) {
            entries.push(format!("{line}\n{address}\n"));
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;

    use super::*;
    use crate::types::Codec;
    use crate::{Answer, Response};

    /// Has a playlist for each height in an address like `https://cdn.example.com/720/master.m3u8`.
    struct Server;

    impl Fetch for Server {
        fn fetch(
            &self,
            request: Request,
        ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
            assert_eq!(request.headers.len(), 1, "only the Referer");
            let answer: Answer<'_, Response, RequestError> = Box::pin(async move {
                let height = request.url.path().split('/').nth(1).unwrap();
                let body = match height {
                    "480" => return Ok(Response { status: 404, ..Response::default() }),
                    "slow" => {
                        tokio::time::sleep(MAX_WAIT * 2).await;
                        String::new()
                    }
                    "single" => "#EXTM3U\n#EXTINF:4,\npart.ts\n".into(),
                    "elsewhere" => "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9\n\
                                    https://other.org/a.m3u8\n"
                        .into(),
                    height => format!(
                        "#EXTM3U\r\n#EXT-X-VERSION:3\r\n\
                         #EXT-X-STREAM-INF:BANDWIDTH={height}000,RESOLUTION=1x{height}\r\n\
                         index.m3u8?key={height}\r\n"
                    ),
                };
                Ok(Response {
                    status: 200,
                    headers: vec![],
                    body: String::into_bytes(body).into(),
                    ..Response::default()
                })
            });
            answer
        }
    }

    fn stream(folder: &str, height: u32) -> Stream {
        let header = |name: &str, value: &str| Header { name: name.into(), value: value.into() };
        Stream {
            url: format!("https://cdn.example.com/{folder}/master.m3u8"),
            protocol: Protocol::Hls,
            quality: Quality::Height(height),
            codec: Some(Codec::H264),
            headers: vec![header("Referer", "https://example.com/"), header("User-Agent", "me")],
        }
    }

    /// The joined playlist, if there is one.
    async fn joined(mut streams: Vec<Stream>) -> Option<String> {
        let hosts = Hosts::new(&["*.example.com".to_owned()]).unwrap();
        let before = streams.clone();
        add(&Server, &hosts, &mut streams).await;
        assert!(streams.starts_with(&before));
        let added = streams.get(before.len())?;
        assert_eq!((added.protocol, added.quality), (Protocol::Hls, Quality::Adaptive));
        assert_eq!(added.headers, before[0].headers);
        let text = added.url.strip_prefix("data:application/vnd.apple.mpegurl;base64,").unwrap();
        Some(String::from_utf8(BASE64_STANDARD.decode(text).unwrap()).unwrap())
    }

    #[tokio::test]
    async fn joins_the_playlists() {
        let streams = [240, 480, 720, 1080].map(|height| stream(&height.to_string(), height));
        let expected = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=720000,RESOLUTION=1x720\n\
            https://cdn.example.com/720/index.m3u8?key=720\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1080000,RESOLUTION=1x1080\n\
            https://cdn.example.com/1080/index.m3u8?key=1080\n\
            #EXT-X-STREAM-INF:BANDWIDTH=240000,RESOLUTION=1x240\n\
            https://cdn.example.com/240/index.m3u8?key=240\n";
        assert_eq!(joined(streams.into()).await.as_deref(), Some(expected));
    }

    #[tokio::test]
    async fn leaves_out_what_cannot_be_joined() {
        assert_eq!(joined(vec![stream("720", 720)]).await, None);
        assert_eq!(joined(vec![stream("720", 720), stream("480", 480)]).await, None);
        assert_eq!(joined(vec![stream("720", 720), stream("single", 480)]).await, None);
        assert_eq!(joined(vec![stream("720", 720), stream("elsewhere", 480)]).await, None);
        let file = Stream { protocol: Protocol::File, ..stream("240", 240) };
        assert_eq!(joined(vec![stream("720", 720), file]).await, None);
        let other = Stream { codec: Some(Codec::Av1), ..stream("240", 240) };
        assert_eq!(joined(vec![stream("720", 720), other]).await, None);
        let adaptive = Stream { quality: Quality::Adaptive, ..stream("240", 240) };
        assert_eq!(joined(vec![stream("720", 720), stream("1080", 1080), adaptive]).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_wait_forever() {
        let start = tokio::time::Instant::now();
        assert_eq!(joined(vec![stream("720", 720), stream("slow", 480)]).await, None);
        let streams = vec![stream("720", 720), stream("slow", 480), stream("240", 240)];
        assert!(joined(streams).await.is_some());
        assert_eq!(start.elapsed(), MAX_WAIT * 2);
    }
}
