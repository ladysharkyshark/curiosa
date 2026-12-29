use curiosa_plugin::Intro;

/// The animated logo that the site puts in front of most videos. It is the same for tall and wide ones,
/// and so is its sound.
pub fn intro() -> Intro {
    Intro { length: 3100, sound: include_bytes!("intro.sound").to_vec() }
}
