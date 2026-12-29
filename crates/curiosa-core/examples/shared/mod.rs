//! What several examples need.

use std::time::Duration;

use curiosa_core::types::{Protocol, Stream};
use futures_util::StreamExt;

/// Asks for the start of a stream the way a player would, not like a browser. Without the address,
/// because that can contain the visitor's.
pub async fn start(stream: &Stream) -> Result<String, String> {
    if stream.url.starts_with("data:") {
        return Ok("joined from the others".into());
    }
    let error = |error: wreq::Error| error.without_uri().to_string();
    // PornHub's servers want any user agent, and xHamster's redirect to others.
    let client = wreq::Client::builder()
        .user_agent("GStreamer souphttpsrc")
        .redirect(wreq::redirect::Policy::limited(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(error)?;
    let mut request = client.get(&stream.url).header("Range", "bytes=0-4095");
    for header in &stream.headers {
        request = request.header(&header.name, &header.value);
    }
    let response = request.send().await.map_err(error)?;
    let status = response.status();
    if !status.is_success() {
        return Err(status.to_string());
    }
    // Some servers ignore the range and send everything, so this doesn't wait for the end.
    let start = response
        .bytes_stream()
        .next()
        .await
        .unwrap_or_else(|| Ok(Default::default()))
        .map_err(error)?;
    let fine = match stream.protocol {
        Protocol::Hls => start.starts_with(b"#EXTM3U"),
        Protocol::File => start.get(4..8) == Some(b"ftyp"),
    };
    if fine { Ok(status.to_string()) } else { Err(format!("{status}, but not a video")) }
}
