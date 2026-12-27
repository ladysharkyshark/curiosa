//! Answers a plugin with the saved pages from its tests, so that nothing reaches a site.

use std::collections::HashMap;
use std::pin::Pin;

use curiosa_core::types::RequestError;
use curiosa_core::{Fetch, Request, Response};
use serde_json::Value;

/// What `tests/site.json` of a plugin says. `contract.rs` in `curiosa-core` explains the format.
pub struct Saved {
    /// The start of an address, and what is there.
    pub pages: Vec<(String, String)>,
    pub video: String,
    pub creator: String,
    /// The address of the server, for a plugin that has that setting.
    pub server: Option<String>,
}

impl Saved {
    /// `None` if the files don't fit together.
    pub fn read(files: &HashMap<String, String>) -> Option<Self> {
        let site: Value = serde_json::from_str(files.get("site.json")?).ok()?;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let mut pages = Vec::new();
        for page in site["pages"].as_array()? {
            // Lewdex needs a login for everything, and nobody checks that here.
            if let Some(file) = page["file"].as_str() {
                let body = text(&page["before"]) + files.get(file)? + &text(&page["after"]);
                // Those with a login are mostly at addresses of their own, or come before the others.
                if page["login"] != true || site["server"].is_string() {
                    pages.push((text(&page["url"]), body));
                }
            }
        }
        Some(Self {
            pages,
            video: text(&site["video"]["id"]),
            creator: text(&site["creator"]["id"]),
            server: site["server"].as_str().map(Into::into),
        })
    }
}

impl Fetch for Saved {
    fn fetch(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, RequestError>> + Send + '_>> {
        let page = self.pages.iter().find(|(url, _)| request.url.as_str().starts_with(url));
        let (status, body) = page.map_or((404, vec![]), |(_, body)| (200, body.clone().into()));
        Box::pin(async move { Ok(Response { status, body: body.into(), ..Response::default() }) })
    }
}
