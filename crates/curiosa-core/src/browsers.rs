//! Copies logins from the browsers on this computer.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cookie_scoop::{BrowserName, ChromiumBrowser, CookieMode, GetCookiesOptions, get_cookies};

use crate::http::{Cookie, Engine};

/// A browser that someone uses on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledBrowser {
    /// What it is called.
    pub name: &'static str,
    kind: Kind,
    /// The folders of its profiles, the one that was used last first.
    profiles: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Firefox,
    Chromium(ChromiumBrowser),
    Edge,
}

/// The browsers that have cookies here. Only looks for their files, and doesn't read them.
pub fn installed_browsers() -> Vec<InstalledBrowser> {
    let Some(home) = std::env::home_dir() else { return vec![] };
    find(&home, &config_folder(&home, |name| std::env::var_os(name)))
}

/// Where browsers have their settings.
fn config_folder(home: &Path, variable: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    // In a Flatpak, the usual variable is about the folder of Curiosa itself.
    let name =
        if variable("FLATPAK_ID").is_some() { "HOST_XDG_CONFIG_HOME" } else { "XDG_CONFIG_HOME" };
    let config = variable(name).map(PathBuf::from).filter(|path| path.is_absolute());
    config.unwrap_or_else(|| home.join(".config"))
}

fn find(home: &Path, config: &Path) -> Vec<InstalledBrowser> {
    use ChromiumBrowser::{Brave, Chrome, Chromium};
    // Firefox moved from the home folder to `config`. The others are from Flatpak and Snap.
    let known: [(_, _, &[PathBuf]); 8] = [
        (
            "Firefox",
            Kind::Firefox,
            &[
                config.join("mozilla/firefox"),
                home.join(".mozilla/firefox"),
                home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
                home.join(".var/app/org.mozilla.firefox/config/mozilla/firefox"),
                home.join("snap/firefox/common/.mozilla/firefox"),
            ],
        ),
        (
            "LibreWolf",
            Kind::Firefox,
            &[
                config.join("librewolf/librewolf"),
                home.join(".librewolf"),
                home.join(".var/app/io.gitlab.librewolf-community/.librewolf"),
            ],
        ),
        (
            "Zen",
            Kind::Firefox,
            &[
                config.join("zen"),
                home.join(".zen"),
                home.join(".var/app/app.zen_browser.zen/.zen"),
            ],
        ),
        ("Floorp", Kind::Firefox, &[config.join("floorp"), home.join(".floorp")]),
        (
            "Chromium",
            Kind::Chromium(Chromium),
            &[
                config.join("chromium"),
                home.join(".var/app/org.chromium.Chromium/config/chromium"),
                home.join("snap/chromium/common/chromium"),
            ],
        ),
        (
            "Brave",
            Kind::Chromium(Brave),
            &[
                config.join("BraveSoftware/Brave-Browser"),
                home.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser"),
            ],
        ),
        (
            "Chrome",
            Kind::Chromium(Chrome),
            &[
                config.join("google-chrome"),
                home.join(".var/app/com.google.Chrome/config/google-chrome"),
            ],
        ),
        ("Edge", Kind::Edge, &[config.join("microsoft-edge")]),
    ];
    let browsers = known.into_iter().map(|(name, kind, roots)| {
        let files: &[&str] = match kind {
            Kind::Firefox => &["cookies.sqlite"],
            _ => &["Cookies", "Network/Cookies"],
        };
        let mut profiles: Vec<(SystemTime, PathBuf)> = roots
            .iter()
            .filter_map(|root| std::fs::read_dir(root).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
            .filter_map(|profile| Some((used(&profile, files)?, profile)))
            .collect();
        profiles.sort_by_key(|(used, _)| Reverse(*used));
        let profiles = profiles.into_iter().map(|(_, profile)| profile).collect();
        InstalledBrowser { name, kind, profiles }
    });
    browsers.filter(|browser| !browser.profiles.is_empty()).collect()
}

/// When a profile last wrote cookies, if it has any.
fn used(profile: &Path, files: &[&str]) -> Option<SystemTime> {
    let file = files.iter().map(|file| profile.join(file)).find(|file| file.is_file())?;
    // New cookies go into a second file first.
    let mut newer = file.clone().into_os_string();
    newer.push("-wal");
    let time = |file: &Path| file.metadata().ok()?.modified().ok();
    time(&file).max(time(newer.as_ref()))
}

impl InstalledBrowser {
    /// The cookies that a profile would send to these addresses, or why there are none.
    pub async fn cookies(
        &self,
        profile: &Path,
        addresses: &[String],
    ) -> Result<Vec<Cookie>, String> {
        let (Some(first), Some(profile)) = (addresses.first(), profile.to_str()) else {
            return Ok(vec![]);
        };
        let options = GetCookiesOptions::new(first)
            .origins(addresses.to_vec())
            .mode(CookieMode::Merge)
            // Someone may have to unlock their keyring first.
            .timeout_ms(60_000);
        let options = match self.kind {
            Kind::Firefox => options.browsers(vec![BrowserName::Firefox]).firefox_profile(profile),
            Kind::Chromium(browser) => options
                .browsers(vec![BrowserName::Chrome])
                .chromium_browser(browser)
                .chrome_profile(profile),
            Kind::Edge => options.browsers(vec![BrowserName::Edge]).edge_profile(profile),
        };
        let result = get_cookies(options).await;
        for warning in &result.warnings {
            log::warn!("{}: {warning}", self.name);
        }
        if result.cookies.is_empty() && !result.warnings.is_empty() {
            return Err(result.warnings.join(" "));
        }
        let cookies = result.cookies.into_iter().filter_map(|cookie| {
            Some(Cookie {
                domain: cookie.domain?,
                host_only: cookie.host_only.unwrap_or(true),
                path: cookie.path.unwrap_or_else(|| "/".into()),
                expires: cookie.expires,
                name: cookie.name,
                value: cookie.value,
            })
        });
        Ok(cookies.collect())
    }

    /// What kind of browser it is.
    pub fn engine(&self) -> Engine {
        if self.kind == Kind::Firefox { Engine::Firefox } else { Engine::Chromium }
    }

    /// The folders of its profiles, the one that was used last first.
    pub fn profiles(&self) -> &[PathBuf] {
        &self.profiles
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;

    const SITE: &str = "https://www.example.com/";

    fn folder(path: PathBuf) -> PathBuf {
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// As in Firefox 152: times are in milliseconds.
    fn firefox(profile: &Path, rows: &[(&str, &str, &str)]) -> Connection {
        let db = Connection::open(profile.join("cookies.sqlite")).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.execute_batch(
            "PRAGMA user_version = 17;
             CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL,
                 name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, isSecure INTEGER,
                 isHttpOnly INTEGER, sameSite INTEGER, isPartitionedAttributeSet INTEGER);",
        )
        .unwrap();
        for (host, name, attributes) in rows {
            let sql = "INSERT INTO moz_cookies VALUES
                       (NULL, ?3, ?2, 'secret', ?1, '/', 4000000000000, 1, 1, 0, 0)";
            db.execute(sql, [host, name, attributes]).unwrap();
        }
        db
    }

    #[test]
    fn looks_outside_the_flatpak() {
        let folder = |variables: &[(&str, &str)]| {
            let value = |name: &str| variables.iter().find(|(known, _)| *known == name);
            config_folder(Path::new("/home/me"), |name| value(name).map(|(_, value)| value.into()))
        };
        let own = ("XDG_CONFIG_HOME", "/home/me/.var/app/curiosa/config");
        let flatpak = ("FLATPAK_ID", "curiosa");
        assert_eq!(folder(&[]), Path::new("/home/me/.config"));
        assert_eq!(folder(&[("XDG_CONFIG_HOME", "/other")]), Path::new("/other"));
        assert_eq!(folder(&[own, flatpak]), Path::new("/home/me/.config"));
        let host = ("HOST_XDG_CONFIG_HOME", "/other");
        assert_eq!(folder(&[own, flatpak, host]), Path::new("/other"));
    }

    #[tokio::test]
    async fn reads_firefox_while_it_runs() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join(".config");
        let old = folder(home.path().join(".mozilla/firefox/a.default"));
        let new = folder(config.join("mozilla/firefox/b.default-release"));
        folder(config.join("mozilla/firefox/Crash Reports"));
        firefox(&old, &[]);
        std::thread::sleep(std::time::Duration::from_millis(20));
        // Stays open, so that the cookies are still in the second file.
        let _open = firefox(
            &new,
            &[
                (".example.com", "login", ""),
                ("www.example.com", "exact", ""),
                ("other.example.com", "other", ""),
                (".example.com", "container", "^userContextId=1"),
            ],
        );

        let browsers = find(home.path(), &config);
        assert_eq!(browsers.len(), 1);
        assert_eq!(browsers[0].name, "Firefox");
        assert_eq!(browsers[0].profiles(), [new.clone(), old.clone()]);
        let mut cookies = browsers[0].cookies(&new, &[SITE.into()]).await.unwrap();
        cookies.sort_by(|a, b| a.name.cmp(&b.name));
        let cookie = |name: &str, domain: &str, host_only| Cookie {
            name: name.into(),
            value: "secret".into(),
            domain: domain.into(),
            host_only,
            path: "/".into(),
            expires: Some(4_000_000_000),
        };
        let expected =
            [cookie("exact", "www.example.com", true), cookie("login", "example.com", false)];
        assert!(cookies == expected);
        assert!(browsers[0].cookies(&old, &[SITE.into()]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn reads_chromium() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join(".config");
        let profile = folder(config.join("chromium/Default"));
        let db = Connection::open(profile.join("Cookies")).unwrap();
        db.execute_batch(
            "CREATE TABLE meta (key TEXT, value TEXT);
             INSERT INTO meta VALUES ('version', '24');
             CREATE TABLE cookies (host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT,
                 encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER,
                 is_httponly INTEGER, samesite INTEGER);
             INSERT INTO cookies VALUES ('.example.com', '', 'login', 'secret', x'', '/',
                 15644473600000000, 1, 1, -1);",
        )
        .unwrap();
        let browsers = find(home.path(), &config);
        assert_eq!((browsers.len(), browsers[0].name), (1, "Chromium"));
        let cookies = browsers[0].cookies(&profile, &[SITE.into()]).await.unwrap();
        assert_eq!((cookies[0].name.as_str(), cookies[0].expires), ("login", Some(4_000_000_000)));
    }
}
