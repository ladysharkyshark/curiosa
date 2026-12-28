//! Turns the cookies of someone's login into a token for the API, as the site's own script does.

use curiosa_plugin::*;
use serde_json::Value;

use crate::SITE;

/// Where the site gets its tokens. The cookie for it has this path.
pub const TOKEN_PAGE: &str = "https://auth2.redgifs.com/oauth2/token";
/// The site's own name there, which everyone gets with its script.
const CLIENT: &str = "e06c34dac7654821bcb37e0393b54350";
/// What the site's script names. It wasn't tried without.
const SDK: &str = "JavaScript/4.1.1";
/// How long the `id_token` lasts. `expires_in` is for the `access_token`, which lasts a day.
const LIFETIME: u64 = 60 * 60;
/// A token is replaced a bit before it ends.
const SPARE: u64 = 60;

/// For what only an account has. Without a login, the site would answer with that of a visitor.
pub fn needed() -> Result<()> {
    if logged_in() { Ok(()) } else { Err(Error::LoginRequired) }
}

/// A new token, and for how many seconds it can be used. Each call replaces the cookie of the login.
pub async fn token() -> Result<(String, u32)> {
    let body = format!("client_id={CLIENT}&grant_type=refresh_token");
    let request =
        Request { method: Method::Post, body: body.into_bytes(), ..Request::get(TOKEN_PAGE) };
    let request = request
        .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .header("Kinde-SDK", SDK)
        .header("Origin", SITE)
        .header("Referer", &format!("{SITE}/"));
    let answer = match request.send().await {
        // The cookie is missing, or too old.
        Err(Error::Request(RequestError::Status(400 | 401))) => return Err(Error::LoginRequired),
        answer => answer?,
    };
    read(&serde_json::from_slice(&answer.body)?)
}

fn read(answer: &Value) -> Result<(String, u32)> {
    // The API takes this one, and not `access_token`.
    let token = answer["id_token"].as_str().or_changed("no token for the login")?;
    let seconds = answer["expires_in"].as_u64().unwrap_or(0).min(LIFETIME).saturating_sub(SPARE);
    Ok((token.into(), seconds.try_into().unwrap_or(u32::MAX)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_token_lasts_an_hour_at_most() {
        let read = |seconds: u64| {
            let answer = serde_json::json!({ "id_token": "a.b.c", "expires_in": seconds });
            super::read(&answer).unwrap().1
        };
        assert_eq!(read(86_400), 3_540);
        assert_eq!(read(600), 540);
        assert_eq!(read(30), 0);
    }
}
