//! For plugin authors: makes the `sound` of an intro out of videos that start with it, or says how
//! similar the start of videos is to one. Reads MPEG-TS or MP4 with AAC, such as the first parts of HLS
//! streams one after another.
//!
//! ```sh
//! cargo run -p curiosa-core --example intro -- make MILLISECONDS intro.sound VIDEOS
//! cargo run -p curiosa-core --example intro -- compare intro.sound VIDEOS
//! ```
//!
//! `make` tries the print of each video, and writes the one that is most like the others.

use std::time::Duration;

use curiosa_core::IntroSound;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let usage = "needs `make MILLISECONDS PRINT VIDEOS` or `compare PRINT VIDEOS`";
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next().ok_or(usage)?;
    let length = match command.as_str() {
        "make" => Some(arguments.next().ok_or(usage)?.parse().map(Duration::from_millis)?),
        "compare" => None,
        _ => return Err(usage.into()),
    };
    let file = arguments.next().ok_or(usage)?;
    let mut sounds = Vec::new();
    for video in arguments {
        match IntroSound::read(&std::fs::read(&video)?) {
            Some(sound) => sounds.push((video, sound)),
            None => println!("  none  {video}"),
        }
    }
    if let Some(length) = length {
        let prints = sounds.iter().map(|(_, sound)| sound.print(length));
        let best = prints.max_by(|one, other| {
            // The median, so that a few videos with other sound change nothing.
            let similar = |print: &[u8]| {
                let similar = sounds.iter().map(|(_, sound)| sound.similarity(print));
                let mut similar: Vec<_> = similar.map(|similar| similar.unwrap_or(0.0)).collect();
                similar.sort_by(f32::total_cmp);
                similar[similar.len() / 2]
            };
            similar(one).total_cmp(&similar(other))
        });
        std::fs::write(&file, best.ok_or("no video has sound")?)?;
    }
    let print = std::fs::read(&file)?;
    let similar = sounds.iter().map(|(video, sound)| (sound.similarity(&print), video));
    let mut similar: Vec<_> = similar.collect();
    similar.sort_by(|one, other| one.0.unwrap_or(-1.0).total_cmp(&other.0.unwrap_or(-1.0)));
    for (similar, video) in similar {
        match similar {
            Some(similar) => println!("{similar:6.3}  {video}"),
            None => println!(" short  {video}"),
        }
    }
    Ok(())
}
