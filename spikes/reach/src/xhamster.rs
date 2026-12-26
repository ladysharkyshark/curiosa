//! The site scrambles the addresses of its streams. How to undo that comes from yt-dlp's extractor,
//! which is in the public domain. The site changes the constants now and then.

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::Value;
use wreq::Client;

use crate::{Stream, page};

const HOST: &str = "https://xhamster.com";

const TABLE: &[u8; 64] = b"mK5kEwoGMevnTQcqLdYz-jt394J6xy_10hSIPAROBW8lCUrZiHVDp2gNufsbX7aF";
const KEY: u32 = 1237489019;
const ORDER: [u8; 6] = [4, 5, 1, 0, 2, 3];

/// The next pseudorandom byte of one of the site's six generators.
fn next(algorithm: u8, state: &mut u32) -> u8 {
    let mut s = *state;
    let mul = u32::wrapping_mul;
    let output = match algorithm {
        0 => {
            s = s.wrapping_add(0x8164d35d);
            let e = mul(s ^ (s >> 15), 0x37c82373);
            let e = mul(e ^ (e >> 13), 0x0a4955d1);
            e ^ (e >> 16)
        }
        1 => {
            s = mul(s, 0xc2569a5d).wrapping_add(0x0299b133);
            (s ^ (s >> 17)) >> (((s >> 28) + 8) % 32)
        }
        2 => {
            s = s.wrapping_add(0x697d0bb7);
            let e = s ^ (s << 7);
            mul(e ^ (e >> 11), 0xfb43a483) >> 19
        }
        3 => {
            s = s.wrapping_add(0xe5939839);
            let e = (s.rotate_left(11) ^ s).wrapping_add(0x2965c351);
            mul(e ^ (e >> 12), 0x0228ce65) >> 21
        }
        4 => {
            s = mul(s, 0xaadad1e9).wrapping_add(0xec5e86a1);
            (s ^ (s >> 13)).rotate_left(32 - (s >> 27))
        }
        _ => {
            s = s.wrapping_add(0xa645b893);
            let e = mul(s, 0x6a077c9d);
            let e = mul(e ^ (e >> 16), 0xd6ea4269);
            (e ^ (e >> 12)).wrapping_add(s >> 7) >> 8
        }
    };
    *state = s;
    output as u8
}

/// Base64 with the site's own alphabet and no padding.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for group in text.as_bytes().chunks(4) {
        let mut bits = 0u32;
        for index in 0..4 {
            let digit = match group.get(index) {
                Some(byte) => TABLE.iter().position(|entry| entry == byte)?,
                None => 0,
            };
            bits = bits << 6 | digit as u32;
        }
        bytes.extend(&bits.to_be_bytes()[1..group.len()]);
    }
    Some(bytes)
}

fn unscramble(text: &str) -> Option<String> {
    if text.starts_with("http") {
        return Some(text.into());
    }
    let bytes = decode(text)?;
    let (data, seed) = bytes.split_last_chunk::<4>()?;
    let seed = u32::from_le_bytes(*seed) ^ KEY;
    let algorithm = ORDER[(seed.wrapping_mul(0xe8980ba3) >> 16) as usize % 6];
    let mut state = seed.wrapping_add(KEY);
    let mut url: Vec<u8> = data.iter().map(|byte| byte ^ next(algorithm, &mut state)).collect();
    url.pop();
    String::from_utf8(url).ok().filter(|url| url.starts_with("http"))
}

fn initials(html: &str) -> Result<Value> {
    let start = Regex::new(r"window\.initials\s*=\s*").unwrap();
    let start = start.find(html).context("no window.initials in the page")?.end();
    let mut values = serde_json::Deserializer::from_str(&html[start..]).into_iter();
    Ok(values.next().context("window.initials is empty")??)
}

/// Whether the site wants to verify the visitor's age first.
fn wants_age(html: &str) -> bool {
    html.contains(r#""isAgeVerificationRequired":true"#)
        && !html.contains(r#""isAgeVerified":true"#)
}

fn video_urls(html: &str) -> Vec<String> {
    // Some links have the title before the ID.
    let link = Regex::new(r#"href="(https://xhamster\.com/videos/(?:[^"?/]+-)?[0-9A-Za-z]+)""#);
    let link = link.unwrap();
    let mut urls: Vec<_> = link.captures_iter(html).map(|found| found[1].to_owned()).collect();
    urls.dedup();
    urls
}

fn from_settings(settings: &Value) -> Vec<Stream> {
    let mut streams = Vec::new();
    let mut add = |quality: &str, item: &Value| {
        for key in ["url", "fallback"] {
            let Some(text) = item[key].as_str() else { continue };
            match unscramble(text) {
                Some(url) => {
                    let stream = Stream::new(quality, &url);
                    if !streams.contains(&stream) {
                        streams.push(stream);
                    }
                }
                None => eprintln!("  could not unscramble {quality} {key}"),
            }
        }
    };
    let sources = &settings["sources"];
    let hls = &sources["hls"];
    add("hls", hls);
    // Newer pages may have one of these per codec.
    for (codec, item) in hls.as_object().into_iter().flatten().filter(|(_, item)| item.is_object())
    {
        add(codec, item);
    }
    for (_, items) in sources["standard"].as_object().into_iter().flatten() {
        for item in items.as_array().into_iter().flatten() {
            let quality = item["quality"].as_str().or(item["label"].as_str()).unwrap_or("?");
            add(quality, item);
        }
    }
    streams
}

pub async fn streams(client: &Client, terms: &str) -> Result<(String, Vec<Stream>)> {
    let html = page(client, &format!("{HOST}/search/{terms}"), "xhamster-search").await?;
    if wants_age(&html) {
        bail!("the site requires age verification");
    }
    let urls = video_urls(&html);
    eprintln!("  {} videos", urls.len());

    let address = urls.get(urls.len() / 2).context("no videos in the results")?;
    let html = page(client, address, "xhamster-video").await?;
    if wants_age(&html) {
        bail!("the video requires age verification");
    }
    let initials = initials(&html)?;
    let video = &initials["videoModel"];
    eprintln!("  title: {}, {} s", video["title"], video["duration"]);
    let plain = video["sources"].as_object().map(|sources| sources.keys().collect::<Vec<_>>());
    eprintln!("  unscrambled sources: {plain:?}");
    let sources = &initials["xplayerSettings"]["sources"];
    let kinds = sources.as_object().map(|sources| sources.keys().collect::<Vec<_>>());
    eprintln!("  player sources: {kinds:?}");

    Ok((address.clone(), from_settings(&initials["xplayerSettings"])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(bytes: &[u8]) -> String {
        let mut text = String::new();
        for group in bytes.chunks(3) {
            let bits = group.iter().fold(0u32, |bits, byte| bits << 8 | u32::from(*byte));
            let bits = bits << (8 * (3 - group.len()));
            for index in 0..=group.len() {
                text.push(TABLE[(bits >> (18 - 6 * index)) as usize & 63] as char);
            }
        }
        text
    }

    #[test]
    fn notices_the_age_check() {
        assert!(wants_age(r#"{"isAgeVerified":false,"isAgeVerificationRequired":true}"#));
        assert!(!wants_age(r#"{"isAgeVerified":true,"isAgeVerificationRequired":false}"#));
    }

    #[test]
    fn finds_links_with_and_without_a_title() {
        let html = r#"<a href="https://xhamster.com/videos/xhAb12"><a href="https://xhamster.com/videos/a-title-xhCd34">
            <a href="https://xhamster.com/creators/videos/name">"#;
        let expected =
            ["https://xhamster.com/videos/xhAb12", "https://xhamster.com/videos/a-title-xhCd34"];
        assert_eq!(video_urls(html), expected);
    }

    /// Scrambles the way that `unscramble` undoes, with seeds that use every generator.
    #[test]
    fn round_trip() {
        let url = "https://video.example/1080p.h264.mp4";
        let mut used = [false; 6];
        for seed in 0..200u32 {
            let algorithm = ORDER[(seed.wrapping_mul(0xe8980ba3) >> 16) as usize % 6];
            used[usize::from(algorithm)] = true;
            let mut state = seed.wrapping_add(KEY);
            let mut bytes: Vec<u8> =
                format!("{url}\0").bytes().map(|byte| byte ^ next(algorithm, &mut state)).collect();
            bytes.extend((seed ^ KEY).to_le_bytes());
            assert_eq!(unscramble(&encode(&bytes)).as_deref(), Some(url));
        }
        assert_eq!(used, [true; 6]);
    }
}
