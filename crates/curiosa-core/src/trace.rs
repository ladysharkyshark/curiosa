//! What the log says about the connections to the sites. It is there to find out from one log why a site
//! refuses the app. It has no addresses of the site's servers or the visitor, and no values of cookies.

use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::net::lookup_host;
use wreq::dns::{Name, Resolve, Resolving};

use crate::http::Engine;
use crate::masked::mask;

/// The system's own lookup of names, with a line in the log.
pub struct Lookup;

impl Resolve for Lookup {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let start = Instant::now();
            let found = lookup_host((name.as_str(), 0)).await;
            let result = match &found {
                Ok(_) => "",
                Err(_) => " failed",
            };
            let time = start.elapsed().as_secs_f32();
            let found = found.map(Iterator::collect::<Vec<_>>);
            let all = found.as_deref().unwrap_or_default();
            let new = all.iter().filter(|address| address.is_ipv6()).count();
            log::debug!(
                "looking up {}{result}: {} IPv4, {new} IPv6, {time:.2} s",
                mask(name.as_str()),
                all.len() - new,
            );
            Ok(Box::new(found?.into_iter()) as _)
        })
    }
}

/// Numbers instead of addresses, which still say what is the same.
struct Numbers<T>(Mutex<Vec<T>>);

impl<T: PartialEq> Numbers<T> {
    const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// Its number, and whether it is new.
    fn of(&self, item: T) -> (usize, bool) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match all.iter().position(|known| *known == item) {
            Some(place) => (place + 1, false),
            None => {
                all.push(item);
                (all.len(), true)
            }
        }
    }
}

/// How an answer came, in words. `time` is until its headers were there.
pub fn describe(
    response: &wreq::Response,
    engine: Engine,
    cookies: &[String],
    time: Duration,
) -> String {
    static SERVERS: Numbers<std::net::IpAddr> = Numbers::new();
    static CONNECTIONS: Numbers<(SocketAddr, SocketAddr)> = Numbers::new();
    let mut text = format!("{:?} as {engine:?}", response.version());
    if let (Some(ours), Some(theirs)) = (response.local_addr(), response.remote_addr()) {
        let (connection, is_new) = CONNECTIONS.of((ours, theirs));
        let (server, _) = SERVERS.of(theirs.ip());
        let state = if is_new { "new" } else { "used before" };
        let kind = if theirs.is_ipv6() { "IPv6" } else { "IPv4" };
        text += &format!(", connection {connection} ({state}) to server {server} ({kind})");
    }
    text + &format!(", headers after {:.2} s, sent {}", time.as_secs_f32(), names(cookies))
}

/// The names of cookies. Digits can belong to an account, and long rows of hexadecimal digits can be
/// calculated from the visitor.
pub fn names<T: AsRef<str>>(cookies: &[T]) -> String {
    if cookies.is_empty() {
        return "no cookies".into();
    }
    let names: Vec<_> = cookies.iter().map(|name| masked(name.as_ref())).collect();
    format!("the cookies {}", names.join(" "))
}

fn masked(name: &str) -> String {
    let is_code = |part: &str| part.len() >= 12 && part.bytes().all(|b| b.is_ascii_hexdigit());
    let parts: Vec<_> =
        name.split('_').map(|part| if is_code(part) { "*".into() } else { mask(part) }).collect();
    parts.join("_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_the_same_without_saying_what_it_is() {
        let numbers = Numbers::new();
        assert_eq!(numbers.of("a"), (1, true));
        assert_eq!(numbers.of("b"), (2, true));
        assert_eq!(numbers.of("a"), (1, false));
        assert_eq!(names::<&str>(&[]), "no cookies");
        assert_eq!(names(&["il", "u123"]), "the cookies il u000");
        assert_eq!(names(&["fg_0123456789abcdefabcdef"]), "the cookies fg_*");
    }
}
