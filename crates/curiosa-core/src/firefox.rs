//! What Firefox sends, so that sites that got a login from it see the same browser in Curiosa.
//!
//! `wreq-util` ends at Firefox 151, which differs in more than its number. All of this was recorded
//! from the real Firefox. `docs/sites.md` says how to do that again for a newer one.

use wreq::Emulation;
use wreq::header::{HeaderMap, HeaderName, HeaderValue, OrigHeaderMap};
use wreq::http2::{StreamDependency, StreamId};
use wreq_util::{Platform, Profile};

/// Without the two ciphers with ECDSA and CBC, which Firefox no longer offers.
const CIPHERS: &str = "TLS_AES_128_GCM_SHA256:TLS_CHACHA20_POLY1305_SHA256:TLS_AES_256_GCM_SHA384:\
    TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256:TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256:\
    TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256:TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256:\
    TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384:TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384:\
    TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA:TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA:\
    TLS_RSA_WITH_AES_128_GCM_SHA256:TLS_RSA_WITH_AES_256_GCM_SHA384:TLS_RSA_WITH_AES_128_CBC_SHA:\
    TLS_RSA_WITH_AES_256_CBC_SHA";
const CURVES: &str = "X25519MLKEM768:X25519:P-256:P-384:P-521";
/// For a page that someone opens. In this order.
const HEADERS: [(&str, &str); 11] = [
    ("User-Agent", "Mozilla/5.0 (X11; Linux x86_64; rv:162.0) Gecko/20100101 Firefox/162.0"),
    ("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    ("Accept-Language", "en-US,en;q=0.9"),
    ("Accept-Encoding", "gzip, deflate, br, zstd"),
    ("Upgrade-Insecure-Requests", "1"),
    ("Sec-Fetch-Dest", "document"),
    ("Sec-Fetch-Mode", "navigate"),
    ("Sec-Fetch-Site", "none"),
    ("Sec-Fetch-User", "?1"),
    ("Priority", "u=0, i"),
    ("TE", "trailers"),
];
/// The name of the browser that the core looks like, for players that load videos themselves. Some video servers
/// refuse those that send another one, or none.
pub const USER_AGENT: &str = HEADERS[0].1;

/// Where these go, if a request has them.
const AFTER_ENCODING: [&str; 2] = ["Referer", "Cookie"];

/// Firefox 162 on Linux. Also on Android, because the plugins read the pages for computers.
pub fn firefox() -> Emulation {
    let like = wreq_util::Emulation::builder();
    let like = like.profile(Profile::Firefox151).platform(Platform::Linux).build();
    let mut firefox = wreq::IntoEmulation::into_emulation(like);
    if let Some(tls) = &mut firefox.tls_options {
        tls.cipher_list = Some(CIPHERS.into());
        tls.curves_list = Some(CURVES.into());
    }
    if let Some(http2) = &mut firefox.http2_options {
        let weight = 41;
        http2.headers_stream_dependency =
            Some(StreamDependency::new(StreamId::zero(), weight, false));
    }
    firefox.headers = HeaderMap::new();
    firefox.orig_headers = OrigHeaderMap::new();
    firefox.orig_headers.insert("Host");
    for (name, value) in HEADERS {
        let lower = HeaderName::from_bytes(name.as_bytes()).expect("a valid name");
        firefox.headers.insert(lower, HeaderValue::from_static(value));
        firefox.orig_headers.insert(name);
        if name == "Accept-Encoding" {
            for name in AFTER_ENCODING {
                firefox.orig_headers.insert(name);
            }
        }
    }
    firefox
}

#[cfg(test)]
pub(crate) mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// The start of what the client sends to a server that never answers with more than this.
    pub async fn sent(like: Emulation, scheme: &str, answer: &[u8]) -> Vec<u8> {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("{scheme}://{}/", server.local_addr().unwrap());
        let client = wreq::Client::builder().emulation(like).no_proxy().build().unwrap();
        let request = client.get(url).header("cookie", "a=1").header("referer", "https://a.test/");
        let read = async {
            let (mut connection, _) = server.accept().await.unwrap();
            let mut all = Vec::new();
            loop {
                assert!(connection.read_buf(&mut all).await.unwrap() > 0);
                let done = match scheme {
                    // A record says how long it is.
                    "https" => {
                        all.len() > 5
                            && all.len() >= 5 + usize::from(u16::from_be_bytes([all[3], all[4]]))
                    }
                    _ => all.ends_with(b"\r\n\r\n"),
                };
                if done {
                    connection.write_all(answer).await.unwrap();
                    return all;
                }
            }
        };
        tokio::join!(read, request.send()).0
    }

    /// Splits off a list whose length comes first, in this many bytes.
    fn list<'a>(data: &mut &'a [u8], bytes: usize) -> &'a [u8] {
        let (length, rest) = data.split_at(bytes);
        let length = length.iter().fold(0, |all, byte| all * 256 + usize::from(*byte));
        let (list, rest) = rest.split_at(length);
        *data = rest;
        list
    }

    fn numbers(list: &[u8]) -> Vec<u16> {
        list.chunks(2).map(|two| u16::from_be_bytes([two[0], two[1]])).collect()
    }

    /// The expected values are from the real Firefox 162.0.2 on Linux.
    #[tokio::test]
    async fn encrypts_like_firefox() {
        let hello = sent(firefox(), "https", b"").await;
        // After the headers of the record and the message, the version and the random number.
        let mut rest = &hello[5 + 4 + 2 + 32..];
        list(&mut rest, 1);
        assert_eq!(
            numbers(list(&mut rest, 2)),
            [
                0x1301, 0x1303, 0x1302, 0xc02b, 0xc02f, 0xcca9, 0xcca8, 0xc02c, 0xc030, 0xc013,
                0xc014, 0x9c, 0x9d, 0x2f, 0x35
            ]
        );
        list(&mut rest, 1);
        let mut extensions = list(&mut rest, 2);
        let mut kinds = Vec::new();
        while !extensions.is_empty() {
            let (kind, after) = extensions.split_at(2);
            extensions = after;
            let mut content = list(&mut extensions, 2);
            kinds.extend(numbers(kind));
            if kind == [0, 10] {
                let groups = numbers(list(&mut content, 2));
                assert_eq!(groups, [0x11ec, 0x1d, 0x17, 0x18, 0x19]);
            }
        }
        // An address has no server name, which would be a 0 at the start.
        assert_eq!(
            kinds,
            [
                0x17, 0xff01, 0xa, 0xb, 0x23, 0x10, 0x5, 0x22, 0x12, 0x33, 0x2b, 0xd, 0x2d, 0x1c,
                0x1b, 0xfe0d
            ]
        );
    }

    #[tokio::test]
    async fn has_the_headers_of_firefox() {
        let request = sent(firefox(), "http", b"HTTP/1.1 204 No Content\r\n\r\n").await;
        let request = String::from_utf8(request).unwrap();
        let names = request.lines().skip(1).filter_map(|line| Some(line.split_once(": ")?.0));
        let ours = ["User-Agent", "Accept", "Accept-Language", "Accept-Encoding"];
        let expected = ours.iter().chain(&AFTER_ENCODING);
        let expected = expected.chain(HEADERS[4..].iter().map(|(name, _)| name)).copied();
        let names = names.filter(|name| !["Host", "Connection"].contains(name));
        assert_eq!(names.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
        assert!(request.contains("Linux x86_64; rv:162.0"));
        assert!(request.contains("Accept-Encoding: gzip, deflate, br, zstd\r\n"));
    }
}
