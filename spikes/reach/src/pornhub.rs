use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::Value;
use wreq::Client;

use crate::{Stream, page};

const HOST: &str = "https://www.pornhub.com";

/// The page that computes a cookie in JavaScript and then reloads.
fn is_challenge(html: &str) -> bool {
    html.contains("RNKEY") || html.contains(r#"onload="go()""#)
}

fn video_ids(html: &str) -> Vec<String> {
    let link = Regex::new(r#"href="/view_video\.php\?viewkey=([0-9a-z]+)"#).unwrap();
    let mut ids: Vec<String> = Vec::new();
    for found in link.captures_iter(html) {
        if !ids.iter().any(|id| *id == found[1]) {
            ids.push(found[1].into());
        }
    }
    ids
}

/// The player's settings, which are JSON in a script.
fn flashvars(html: &str) -> Result<Value> {
    let start = Regex::new(r"var\s+flashvars_\d+\s*=\s*").unwrap();
    let start = start.find(html).context("no flashvars in the page")?.end();
    let mut values = serde_json::Deserializer::from_str(&html[start..]).into_iter();
    Ok(values.next().context("flashvars are empty")??)
}

fn quality(definition: &Value) -> String {
    match &definition["quality"] {
        Value::String(quality) => quality.clone(),
        other => other.to_string(),
    }
}

fn from_definitions(definitions: &Value) -> Vec<(String, String)> {
    let definitions = definitions.as_array().into_iter().flatten();
    definitions
        .filter_map(|definition| {
            let url = definition["videoUrl"].as_str().filter(|url| !url.is_empty())?;
            Some((quality(definition), url.to_owned()))
        })
        .collect()
}

pub async fn streams(client: &Client, terms: &str) -> Result<(String, Vec<Stream>)> {
    let html =
        page(client, &format!("{HOST}/video/search?search={terms}"), "pornhub-search").await?;
    if is_challenge(&html) {
        bail!("JS challenge on the search page, saved");
    }
    eprintln!("  safe for work only: {}", html.contains("sfw-page"));
    let ids = video_ids(&html);
    eprintln!("  {} videos", ids.len());

    // The page's header can link to other videos, so take one from the middle.
    let id = ids.get(ids.len() / 2).context("no videos in the results")?;
    let address = format!("{HOST}/view_video.php?viewkey={id}");
    let html = page(client, &address, "pornhub-video").await?;
    if is_challenge(&html) {
        bail!("JS challenge on the video page, saved");
    }
    let vars = flashvars(&html)?;
    eprintln!("  title: {}, {} s", vars["video_title"], vars["video_duration"]);

    let mut streams = Vec::new();
    for (quality, url) in from_definitions(&vars["mediaDefinitions"]) {
        // This address lists the MP4 files as JSON.
        if url.contains("/video/get_media") {
            // The site does not always offer them. HLS can still work.
            let list = match page(client, &url, "pornhub-media").await {
                Ok(list) => list,
                Err(error) => {
                    eprintln!("  no MP4 files: {error:#}");
                    continue;
                }
            };
            let list = serde_json::from_str(&list).context("the list of MP4 files")?;
            let files = from_definitions(&list);
            streams.extend(files.iter().map(|(quality, url)| Stream::new(quality, url)));
        } else {
            streams.push(Stream::new(quality, &url));
        }
    }
    Ok((format!("{HOST}/"), streams))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_player_settings() {
        let html = r#"<script>var flashvars_12 = {"a":"};","mediaDefinitions":[
            {"quality":"720","videoUrl":"https:\/\/x\/720.mp4"},
            {"quality":[1080,720],"videoUrl":"https:\/\/x\/master.m3u8?h=1"},
            {"quality":"240","videoUrl":""}]}; var other = 1;</script>"#;
        let found = from_definitions(&flashvars(html).unwrap()["mediaDefinitions"]);
        assert_eq!(found[0], ("720".into(), "https://x/720.mp4".into()));
        assert_eq!(found[1], ("[1080,720]".into(), "https://x/master.m3u8?h=1".into()));
        assert_eq!(found.len(), 2);
    }
}
