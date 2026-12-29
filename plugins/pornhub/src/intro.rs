use curiosa_plugin::Intro;
use serde_json::Value;

/// The animated logo that the site puts in front of most videos. It is the same for tall and wide ones,
/// and so is its sound.
pub fn intro() -> Intro {
    // The video starts between 3.10 and 3.23 seconds, depending on the kind of stream.
    Intro { length: 3250, sound: include_bytes!("intro.sound").to_vec() }
}

/// The intro, if the page of a video says that it has one. That can be wrong.
pub fn of_page(page: &str) -> Option<Intro> {
    let (_, script) = page.split_once("var VIDEO_SHOW")?;
    let (_, json) = script.split_once('=')?;
    let settings: Value = serde_json::Deserializer::from_str(json).into_iter().next()?.ok()?;
    settings["phIntroLength"].as_f64().filter(|seconds| *seconds > 0.0).map(|_| intro())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_says_whether_there_is_one() {
        let has = |text: &str| of_page(text).is_some();
        assert!(has(r#"<script>var VIDEO_SHOW = {"a":1,"phIntroLength":3,"b":{}}; more"#));
        assert!(!has(r#"var VIDEO_SHOW = {"phIntroLength":0};"#));
        assert!(!has(r#"var VIDEO_SHOW = {"a":1};"#));
        assert!(!has("var VIDEO_SHOW = {") && !has("var VIDEO_SHOW") && !has("<html>"));
    }
}
