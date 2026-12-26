use url::{Host, Url};

use crate::types::RequestError;

/// The hosts that a plugin declares.
#[derive(Debug, Default)]
pub struct Hosts(Vec<Pattern>);

#[derive(Debug)]
struct Pattern {
    host: String,
    /// It is for the names below `host`, and not for `host` itself.
    below: bool,
}

impl Hosts {
    /// Fails with the first entry that is not `www.example.com` or `*.example.com`.
    pub fn new<'a>(patterns: impl IntoIterator<Item = &'a String>) -> Result<Self, String> {
        let parse = |pattern: &'a String| {
            let (host, below) = match pattern.strip_prefix("*.") {
                Some(host) => (host, true),
                None => (pattern.as_str(), false),
            };
            // An address would reach into the home network, and `*.com` is as good as everything.
            let fine = host.contains('.')
                && !host.contains('*')
                && matches!(Host::parse(host), Ok(Host::Domain(domain)) if domain == host);
            fine.then(|| Pattern { host: host.into(), below }).ok_or_else(|| pattern.clone())
        };
        patterns.into_iter().map(parse).collect::<Result<_, _>>().map(Self)
    }

    /// Parses an address, if [`allow`](Self::allow) allows it.
    pub fn check(&self, url: &str) -> Result<Url, RequestError> {
        let allowed = Url::parse(url).ok().filter(|url| self.allow(url));
        allowed.ok_or_else(|| RequestError::NotAllowed(url.into()))
    }

    /// The addresses of the hosts. For `*.example.com`, the one of `example.com`.
    #[cfg(target_os = "linux")]
    pub fn addresses(&self) -> Vec<String> {
        self.0.iter().map(|pattern| format!("https://{}/", pattern.host)).collect()
    }

    /// Whether a browser could send a cookie with this domain to one of the hosts.
    pub fn get_cookies_of(&self, domain: &str, host_only: bool) -> bool {
        let is_below = |name: &str, other: &str| {
            name.strip_suffix(other).is_some_and(|start| start.ends_with('.'))
        };
        self.0.iter().any(|Pattern { host, below }| {
            let same = domain == host && (!below || !host_only);
            same || (*below && is_below(domain, host)) || (!host_only && is_below(host, domain))
        })
    }

    /// Whether this is an HTTPS address on one of the hosts.
    pub fn allow(&self, url: &Url) -> bool {
        let plain = url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none();
        let Some(Host::Domain(host)) = url.host() else { return false };
        plain
            && self.0.iter().any(|pattern| match pattern.below {
                true => host
                    .strip_suffix(pattern.host.as_str())
                    .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
                false => host == pattern.host,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(pattern: &str, url: &str) -> bool {
        Hosts::new([&pattern.to_owned()]).unwrap().allow(&Url::parse(url).unwrap())
    }

    #[test]
    fn matches_whole_names() {
        assert!(allow("www.example.com", "https://www.example.com/a?b"));
        assert!(allow("www.example.com", "https://WWW.example.com:443/"));
        assert!(!allow("example.com", "https://www.example.com/"));
        assert!(!allow("example.com", "https://badexample.com/"));
        assert!(!allow("example.com", "https://example.com.evil.test/"));
    }

    #[test]
    fn matches_names_below() {
        assert!(allow("*.example.com", "https://a.example.com/"));
        assert!(allow("*.example.com", "https://a.b.example.com/"));
        assert!(!allow("*.example.com", "https://example.com/"));
        assert!(!allow("*.example.com", "https://badexample.com/"));
    }

    #[test]
    fn refuses_anything_but_plain_https() {
        assert!(!allow("example.com", "http://example.com/"));
        assert!(!allow("example.com", "https://example.com:8443/"));
        assert!(!allow("example.com", "https://user@example.com/"));
        assert!(!allow("example.com", "file://example.com/"));
    }

    #[test]
    fn finds_cookies_for_the_hosts() {
        let hosts = Hosts::new([&"www.example.com".to_owned()]).unwrap();
        assert!(hosts.get_cookies_of("www.example.com", true));
        assert!(hosts.get_cookies_of("example.com", false));
        assert!(!hosts.get_cookies_of("example.com", true));
        assert!(!hosts.get_cookies_of("other.example.com", false));
        assert!(!hosts.get_cookies_of("ple.com", false));
        let hosts = Hosts::new([&"*.example.com".to_owned()]).unwrap();
        assert!(hosts.get_cookies_of("a.example.com", true));
        assert!(hosts.get_cookies_of("example.com", false));
        assert!(!hosts.get_cookies_of("example.com", true));
        assert!(!hosts.get_cookies_of("badexample.com", false));
    }

    #[test]
    fn refuses_bad_patterns() {
        for pattern in
            ["", "*", "*.com", "localhost", "127.0.0.1", "a.*.com", "https://a.b", "a.b/c", "A.b"]
        {
            assert!(Hosts::new([&pattern.to_owned()]).is_err(), "{pattern}");
        }
    }
}
