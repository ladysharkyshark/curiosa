//! What Chrome sends, so that sites that got a login from it see the same browser in Curiosa.
//!
//! `wreq-util` ends at Chrome 149. What differs was recorded from the real Chrome, see
//! `docs/sites.md`.

use wreq::Emulation;
use wreq::header::{HeaderMap, HeaderName, HeaderValue, OrigHeaderMap};
use wreq::http2::{StreamDependency, StreamId};
use wreq_util::{Platform, Profile};

/// Of Chrome on Linux.
pub const VERSION: u32 = 159;
/// The name of the browser that the core looks like with a login from Chrome or the like. For a web view, so
/// that it gets the login as the same browser.
pub const CHROME_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36";

/// For a page that someone opens. In this order.
const HEADERS: [(&str, &str); 14] = [
    ("sec-ch-ua", r#""Google Chrome";v="159", "Not/A)Brand";v="8", "Chromium";v="159""#),
    ("sec-ch-ua-mobile", "?0"),
    ("sec-ch-ua-platform", r#""Linux""#),
    ("upgrade-insecure-requests", "1"),
    ("user-agent", CHROME_USER_AGENT),
    (
        "accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,\
         image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7",
    ),
    ("sec-fetch-site", "none"),
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-user", "?1"),
    ("sec-fetch-dest", "document"),
    ("accept-encoding", "gzip, deflate, br, zstd"),
    ("accept-language", "en-US,en;q=0.9"),
    // Only for their places.
    ("cookie", ""),
    ("priority", "u=0, i"),
];

/// The brands of Chrome, which are different in every version: their names and versions.
pub fn chrome_brands() -> [(&'static str, u32); 3] {
    [("Google Chrome", VERSION), ("Not/A)Brand", 8), ("Chromium", VERSION)]
}

/// Chrome on Linux.
pub fn chromium() -> Emulation {
    let like = wreq_util::Emulation::builder();
    let like = like.profile(Profile::Chrome149).platform(Platform::Linux).build();
    let mut chromium = wreq::IntoEmulation::into_emulation(like);
    if let Some(http2) = &mut chromium.http2_options {
        // 256, because it is counted from 0.
        let weight = 255;
        http2.headers_stream_dependency =
            Some(StreamDependency::new(StreamId::zero(), weight, true));
    }
    chromium.headers = HeaderMap::new();
    chromium.orig_headers = OrigHeaderMap::new();
    for (name, value) in HEADERS {
        if !value.is_empty() {
            chromium.headers.insert(HeaderName::from_static(name), HeaderValue::from_static(value));
        }
        chromium.orig_headers.insert(name);
        if name == "sec-fetch-dest" {
            chromium.orig_headers.insert("referer");
        }
    }
    chromium
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firefox::tests::sent;

    #[tokio::test]
    async fn has_the_headers_of_chrome() {
        let request = sent(chromium(), "http", b"HTTP/1.1 204 No Content\r\n\r\n").await;
        let request = String::from_utf8(request).unwrap().to_lowercase();
        let names = request.lines().skip(1).filter_map(|line| Some(line.split_once(": ")?.0));
        let names: Vec<_> = names.filter(|name| !["host", "connection"].contains(name)).collect();
        let mut expected: Vec<_> = HEADERS.iter().map(|(name, _)| *name).collect();
        expected.insert(10, "referer");
        assert_eq!(names, expected);
        assert!(request.contains("accept-encoding: gzip, deflate, br, zstd\r\n"));
    }

    #[test]
    fn every_place_names_the_same_version() {
        assert!(CHROME_USER_AGENT.contains(&format!("Chrome/{VERSION}.0.0.0 ")));
        let brands = chrome_brands().map(|(name, version)| format!("{name:?};v=\"{version}\""));
        assert_eq!(HEADERS[0].1, brands.join(", "));
    }
}
