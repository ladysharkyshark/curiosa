//! Recognizes the intro that a site puts in front of videos, such as its logo, so that players can
//! skip it.
//!
//! It looks for the sound of the intro at the start of the smallest stream. Unlike the picture, that
//! needs no video decoder, and is the same in every shape and quality. If anything is unclear, the video
//! starts at its beginning.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use realfft::RealFftPlanner;
use symphonia_codec_aac::AacDecoder;
use symphonia_core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::packet::PacketRef;
use symphonia_core::units;
use transmux::{CodecConfig, DemuxEvent};

use crate::Site;
use crate::download::{JobError, join};
use crate::download::{hls::Playlist, job};
use crate::types::{Intro, Media, Protocol, Quality};

/// Someone waits for the video during this.
pub const MAX_WAIT: Duration = Duration::from_secs(2);
/// For shorts, most of which are checked while someone watches the one before.
pub const MAX_WAIT_AHEAD: Duration = Duration::from_secs(5);
/// Parts are at least a second long, and one can be only the start of the file.
const MAX_PARTS: usize = 6;
/// Of a sound.
const MAX_SECONDS: usize = 20;

/// How many numbers a step of a [`Intro`]'s sound has.
const BANDS: usize = 16;
/// Where the lowest band starts and the highest one ends, in Hz. The codecs leave these mostly alone.
const LOWEST: f32 = 100.0;
const HIGHEST: f32 = 4000.0;
/// How many of our own steps are one step of an [`Intro`]. Ours are shorter, because its sound can start
/// anywhere between two.
const FINER: usize = 5;
/// Of our own steps.
const PER_SECOND: usize = 100;
/// The sound can be earlier or later than the picture by this many of our own steps.
const MAX_SHIFT: isize = 30;
/// What is quieter than the loudest by more than this is silence, in decibels.
const QUIETEST: f32 = 60.0;
/// How many steps of an [`Intro`] have to be there, which is 2 seconds.
const MIN_STEPS: usize = 40;
/// How similar the sound has to be. 1 is the same, and unrelated sounds are around 0. Of 135 real videos
/// with an intro, all had at least 0.98, and other sounds at most 0.53.
const SIMILAR: f32 = 0.85;

/// How loud each band is, in decibels.
type Step = [f32; BANDS];

/// Which videos of a site start with its intro, by ID.
#[derive(Default)]
pub struct Intros(Mutex<HashMap<String, bool>>);

impl Intros {
    /// Forgets the intro of a video if it isn't really there, or if that can't be found out.
    /// It looks no longer than `wait`.
    pub async fn check(&self, site: &dyn Site, id: &str, media: &mut Media, wait: Duration) {
        let Some(intro) = &media.intro else { return };
        let known = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let before = known().get(id).copied();
        let is_there = match before {
            Some(is_there) => Some(is_there),
            None => is_there(site, media, intro, wait).await,
        };
        if let Some(is_there) = is_there {
            known().insert(id.to_owned(), is_there);
        }
        if is_there != Some(true) {
            media.intro = None;
        }
    }
}

/// Whether a video starts with this intro. `None` if that can't be found out.
async fn is_there(site: &dyn Site, media: &Media, intro: &Intro, wait: Duration) -> Option<bool> {
    let check = tokio::time::timeout(wait, similarity(site, media, intro)).await;
    let id = &site.info().id;
    match check {
        Ok(Ok(Some(similar))) => {
            log::info!("{id}: the start is like the intro by {similar:.2}");
            Some(similar >= SIMILAR)
        }
        Ok(Ok(None)) => {
            log::info!("{id}: there is no sound to find the intro with");
            None
        }
        Ok(Err(error)) => {
            log::info!("{id}: can't look for the intro: {}", error.without_address());
            None
        }
        Err(_) => {
            log::info!("{id}: looking for the intro takes too long");
            None
        }
    }
}

async fn similarity(
    site: &dyn Site,
    media: &Media,
    intro: &Intro,
) -> Result<Option<f32>, JobError> {
    let height = |quality| match quality {
        Quality::Height(height) => height,
        Quality::Adaptive => u32::MAX,
    };
    // Only HLS, because the sound of other files can be anywhere in them.
    let streams = media.streams.iter();
    let streams = streams
        .filter(|stream| stream.protocol == Protocol::Hls && !stream.url.starts_with("data:"));
    let Some(stream) = streams.min_by_key(|stream| height(stream.quality)) else {
        return Ok(None);
    };
    let headers = &stream.headers;
    let parts = match job::playlist(site, &stream.url, headers).await? {
        Playlist::Parts(parts) => parts,
        Playlist::Main(variants) => {
            let smallest = variants.into_iter().min_by_key(|variant| variant.bandwidth);
            let Some(smallest) = smallest else { return Ok(None) };
            let url = smallest.audio.unwrap_or(smallest.url);
            job::parts(site, url.as_str(), headers).await?
        }
    };
    // Nearly all of it is enough, because the first part often ends together with the intro.
    let wanted = intro.sound.len() / BANDS * FINER * 9 / 10;
    let mut file = Vec::new();
    let mut found = None;
    for part in parts.parts.iter().take(MAX_PARTS) {
        file.extend(job::get_part(site, part, headers).await?);
        // The first one can be only the start of the file.
        let Some(steps) = Sound::read(&file).map(|sound| sound.steps()) else { continue };
        found = compare(&intro.sound, &steps);
        if steps.len() >= wanted {
            break;
        }
    }
    Ok(found)
}

/// The start of the sound of a video.
pub struct Sound {
    samples: Vec<f32>,
    rate: u32,
}

impl Sound {
    /// Reads MPEG-TS or MP4, which can end anywhere. `None` if there is no sound, or no AAC.
    pub fn read(file: &[u8]) -> Option<Self> {
        let mut decoder: Option<(_, AacDecoder)> = None;
        let mut sound = Self { samples: vec![], rate: 0 };
        let mut all = Vec::new();
        let result = join::read_one(&mut Cursor::new(file), file.len() as u64, &mut |event| {
            match event {
                DemuxEvent::TrackAdded(track) | DemuxEvent::TrackUpdated(track) => {
                    if let CodecConfig::Aac { esds, .. } = &track.config
                        && decoder.is_none()
                        && let Some(config) = esds.decoder_specific_info_data()
                    {
                        let mut parameters = AudioCodecParameters::new();
                        parameters.for_codec(CODEC_ID_AAC).with_extra_data(config.into());
                        match AacDecoder::try_new(&parameters, &AudioDecoderOptions::default()) {
                            Ok(new) => decoder = Some((track.track_id, new)),
                            Err(error) => log::debug!("can't decode the sound: {error}"),
                        }
                    }
                }
                DemuxEvent::Sample { track_id, sample, .. } => {
                    let Some((_, decoder)) = decoder.as_mut().filter(|(id, _)| *id == track_id)
                    else {
                        return Ok(());
                    };
                    let (time, length) = (units::Timestamp::ZERO, units::Duration::ZERO);
                    let packet = PacketRef::new(0, time, length, &sample.data);
                    // A damaged one is only missing.
                    let Ok(decoded) = decoder.decode_ref(&packet) else { return Ok(()) };
                    sound.rate = decoded.spec().rate();
                    if sound.samples.len() < sound.rate as usize * MAX_SECONDS {
                        let channels = decoded.num_planes().max(1);
                        decoded.copy_to_vec_interleaved::<f32>(&mut all);
                        let mono = all.chunks_exact(channels);
                        sound
                            .samples
                            .extend(mono.map(|all| all.iter().sum::<f32>() / channels as f32));
                    }
                }
                _ => {}
            }
            Ok(())
        });
        if let Err(error) = result {
            log::debug!("the sound ends early: {error}");
        }
        (!sound.samples.is_empty()).then_some(sound)
    }

    /// How loud it is, 100 times in a second.
    fn steps(&self) -> Vec<Step> {
        // A tenth of a second.
        let size = self.rate as usize / 10;
        if size < 2 {
            return vec![];
        }
        let transform = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        let (mut window, mut waves) = (transform.make_input_vec(), transform.make_output_vec());
        let shape = |index: usize| {
            let turn = std::f32::consts::TAU * index as f32 / size as f32;
            0.5 - 0.5 * turn.cos()
        };
        let shape: Vec<f32> = (0..size).map(shape).collect();
        // The width of each number that comes out, in Hz.
        let width = self.rate as f32 / size as f32;
        let band = |hertz: f32| {
            let place = (hertz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f32;
            (0.0..BANDS as f32).contains(&place).then_some(place as usize)
        };
        let bands: Vec<_> = (0..waves.len()).map(|index| band(index as f32 * width)).collect();

        let mut steps = Vec::new();
        for start in (0..).map(|step| step * self.rate as usize / PER_SECOND) {
            let Some(samples) = self.samples.get(start..start + size) else { break };
            for ((to, from), shape) in window.iter_mut().zip(samples).zip(&shape) {
                *to = from * shape;
            }
            if transform.process(&mut window, &mut waves).is_err() {
                break;
            }
            let mut power = [0.0; BANDS];
            for (wave, band) in waves.iter().zip(&bands) {
                if let Some(band) = band {
                    power[*band] += wave.norm_sqr();
                }
            }
            let scale = (size * size) as f32;
            steps.push(power.map(|power| 10.0 * (power / scale + 1e-12).log10()));
        }
        steps
    }

    /// The `sound` of an [`Intro`] with this length, out of a video that starts with it.
    pub fn print(&self, length: Duration) -> Vec<u8> {
        let steps = self.steps().into_iter().step_by(FINER);
        // The last ones would have something of the video in them.
        let count = (length.as_millis() as usize).saturating_sub(100) * PER_SECOND / 1000 / FINER;
        let steps: Vec<Step> = steps.take(count).collect();
        let quietest = quietest(steps.iter());
        steps.iter().flatten().map(|value| (value - quietest).max(0.0).round() as u8).collect()
    }

    /// How similar the start is to the `sound` of an [`Intro`], up to 1.
    pub fn similarity(&self, print: &[u8]) -> Option<f32> {
        compare(print, &self.steps())
    }
}

fn quietest<'a>(steps: impl Iterator<Item = &'a Step>) -> f32 {
    steps.flatten().fold(f32::MIN, |loudest, value| loudest.max(*value)) - QUIETEST
}

/// The best similarity of any place near the start. `None` if there is too little sound.
fn compare(print: &[u8], steps: &[Step]) -> Option<f32> {
    let (print, _) = print.as_chunks::<BANDS>();
    let print: Vec<Step> = print.iter().map(|step| step.map(f32::from)).collect();
    let at = |shift: isize| {
        let pairs = print.iter().enumerate().filter_map(|(index, step)| {
            let index = (index * FINER).checked_add_signed(shift)?;
            Some((step, steps.get(index)?))
        });
        let pairs: Vec<_> = pairs.collect();
        (pairs.len() >= MIN_STEPS).then(|| correlation(&pairs))
    };
    (-MAX_SHIFT..=MAX_SHIFT).filter_map(at).max_by(f32::total_cmp)
}

/// How much the bands get louder and quieter together. How loud they are in all doesn't matter, because
/// most sounds have more of the low ones.
fn correlation(pairs: &[(&Step, &Step)]) -> f32 {
    let quietest = quietest(pairs.iter().map(|(_, step)| *step));
    let (mut both, mut first, mut second) = (0.0, 0.0, 0.0);
    for band in 0..BANDS {
        let values = || pairs.iter().map(|(a, b)| (a[band], (b[band] - quietest).max(0.0)));
        let count = pairs.len() as f32;
        let (sum_a, sum_b) = values().fold((0.0, 0.0), |sums, (a, b)| (sums.0 + a, sums.1 + b));
        for (a, b) in values() {
            let (a, b) = (a - sum_a / count, b - sum_b / count);
            both += a * b;
            first += a * a;
            second += b * b;
        }
    }
    let size = (first * second).sqrt();
    if size > 0.0 { both / size } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::*;
    use crate::testing::item;
    use crate::types::{Error, Features, Header, Info, RequestError, Stream, Video};
    use crate::{Answer, Core, Library, Response};

    const LENGTH: Duration = Duration::from_secs(3);
    const TS: &[u8] = include_bytes!("download/testdata/intro.ts");
    /// The same tune, but quieter, a bit later, with noise, and with one channel.
    const MP4: &[u8] = include_bytes!("download/testdata/intro.mp4");
    const OTHER: &[u8] = include_bytes!("download/testdata/other.ts");

    #[test]
    fn hears_the_same_intro_in_other_files() {
        let print = Sound::read(TS).unwrap().print(LENGTH);
        assert_eq!(print.len(), 58 * BANDS);
        let similar = |file| Sound::read(file).unwrap().similarity(&print).unwrap();
        println!("{} {} {}", similar(TS), similar(MP4), similar(OTHER));
        assert!(similar(TS) > 0.99);
        assert!(similar(MP4) > SIMILAR);
        assert!(similar(OTHER) < SIMILAR / 2.0);
    }

    #[test]
    fn silence_and_damaged_files_are_no_intro() {
        let print = Sound::read(TS).unwrap().print(LENGTH);
        let silence = Sound { samples: vec![0.0; 48_000 * 4], rate: 48_000 };
        assert!(silence.similarity(&print).unwrap() < SIMILAR);
        let short = Sound { samples: vec![0.0; 48_000], rate: 48_000 };
        assert_eq!(short.similarity(&print), None);
        assert_eq!(silence.similarity(&[]), None);
        assert!(Sound::read(b"").is_none() && Sound::read(b"<!DOCTYPE html>").is_none());
        // Someone else's server can send anything.
        for end in (0..TS.len()).step_by(997) {
            let _ = Sound::read(&TS[..end]);
        }
        let slow = Sound { samples: vec![0.0; 100], rate: 5 };
        assert_eq!(slow.similarity(&print), None);
    }

    /// A site whose videos have all qualities in playlists of their own, as PornHub has.
    struct Fake {
        info: Info,
        requests: AtomicU32,
        intros: Intros,
    }

    impl Site for Fake {
        fn info(&self) -> &Info {
            &self.info
        }

        fn video(&self, id: String) -> Answer<'_, Video> {
            Box::pin(async move {
                let stream = |height, url: String| Stream {
                    url,
                    protocol: Protocol::Hls,
                    quality: height,
                    codec: None,
                    headers: vec![],
                };
                let streams = vec![
                    stream(Quality::Adaptive, "data:x".into()),
                    stream(Quality::Height(1080), "https://a.test/large".into()),
                    stream(Quality::Height(240), format!("https://a.test/{id}")),
                ];
                let sound = Sound::read(TS).unwrap().print(LENGTH);
                let intro = (id != "none").then_some(Intro { length: 3000, sound });
                let mut media = Media { streams, subtitles: vec![], intro };
                self.intros.check(self, &id, &mut media, MAX_WAIT).await;
                Ok(Video {
                    item: item(&id),
                    url: String::new(),
                    description: None,
                    performers: vec![],
                    tags: vec![],
                    related: vec![],
                    liked: None,
                    view_ticket: None,
                    niches: vec![],
                    media: Ok(media),
                })
            })
        }

        fn open<'a>(
            &'a self,
            url: &'a str,
            _: &'a [Header],
        ) -> Answer<'a, (String, Response), RequestError> {
            self.requests.fetch_add(1, Relaxed);
            // As if it was a separate part, which starts in the middle of nothing.
            let (first, second) = TS.split_at(188 * 90);
            let body = match url.rsplit('/').next().unwrap() {
                "with" => b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nparts\n".to_vec(),
                "without" => b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nother-parts\n".to_vec(),
                "parts" => b"#EXTM3U\n#EXTINF:2,\n1.ts\n#EXTINF:2,\n2.ts\n".to_vec(),
                "other-parts" => b"#EXTM3U\n#EXTINF:4,\nother.ts\n".to_vec(),
                "1.ts" => first.to_vec(),
                "2.ts" => second.to_vec(),
                "other.ts" => OTHER.to_vec(),
                "stuck" => return Box::pin(std::future::pending()),
                _ => vec![],
            };
            let status = if body.is_empty() { 404 } else { 200 };
            let response =
                Response { status, headers: vec![], body: body.into(), about: String::new() };
            Box::pin(async move { Ok((url.into(), response)) })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_videos_that_start_with_the_intro_keep_it() {
        let info = Info {
            id: "fake".into(),
            name: "Fake".into(),
            version: 1,
            site_hosts: vec![],
            media_hosts: vec![],
            login_values: vec![],
            login_addresses: vec![],
            token_page: None,
            settings: vec![],
            features: Features::empty(),
            sorts: vec![],
            filters: vec![],
        };
        let site = Arc::new(Fake { info, requests: AtomicU32::new(0), intros: Intros::default() });
        let core = Core::with_sites(vec![site.clone()], Library::in_memory().unwrap());
        let has_intro = async |id: &str| {
            let video = core.video("fake", id.into()).await.unwrap();
            video.media.map(|media| media.intro.is_some())
        };
        assert_eq!(has_intro("none").await, Ok::<_, Error>(false));
        assert_eq!(site.requests.load(Relaxed), 0);
        assert_eq!(has_intro("with").await, Ok(true));
        assert_eq!(has_intro("without").await, Ok(false));
        assert_eq!(site.requests.load(Relaxed), 4 + 3);
        // It is known now.
        assert_eq!(has_intro("with").await, Ok(true));
        assert_eq!(has_intro("without").await, Ok(false));
        assert_eq!(site.requests.load(Relaxed), 4 + 3);
        // The video plays from its start then.
        assert_eq!(has_intro("gone").await, Ok(false));
        assert_eq!(has_intro("stuck").await, Ok(false));
    }
}
