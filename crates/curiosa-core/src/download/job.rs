//! One download, from the site to the finished file.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt};
use tokio::time::Instant;
use url::Url;

use super::hls::{self, HlsError, Part, Parts, Playlist, Variant};
use super::join::{self, JoinError};
use super::kind::{self, Kind};
use super::{delete, tags, unfinished};
use crate::http::{MAX_BODY, OFFLINE, is_offline};
use crate::library::{Job, Saved, SavedFile};
use crate::types::{Codec, Error, Header, Protocol, Quality, RequestError, Stream, Video};
use crate::{CallError, Core, LibraryError, Response, Site, SiteVideo, l10n, words};

/// After this many failures in a row, with nothing new in between, it gives up.
const TRIES: u32 = 7;

/// After this time without reaching the site, it gives up, so that others get their turn. Without any
/// network it waits as long as that takes.
const MAX_UNREACHABLE: Duration = Duration::from_secs(60 * 60);

/// The longest pause between two tries to reach the site.
const MAX_PAUSE: Duration = Duration::from_secs(60);

/// How often to look whether there is a network again. That sends nothing.
const OFFLINE_PAUSE: Duration = Duration::from_secs(5);

/// How many times in a row to ask the site again if it doesn't offer what is partly there. PornHub has two
/// kinds of servers, whose parts differ, and which one it names is luck. It named the other one in 7 of 12 tries
/// on 2026-12-29, and once 4 times in a row.
pub const TRIES_FOR_SAME: u32 = 10;

/// Between those tries, because each one loads the page of the video.
const PAUSE_FOR_SAME: Duration = Duration::from_secs(10);

/// How many parts are on their way at the same time. Browsers do it like this too.
const PARTS_AT_ONCE: usize = 4;

/// Ten seconds of 4K have less than half of it.
const MAX_PART: usize = 100 << 20;

/// How often to look whether another window of the app is done with a file.
const OTHER_WINDOW: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error(transparent)]
    Call(#[from] CallError),
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Playlist(#[from] HlsError),
    #[error(transparent)]
    Join(#[from] JoinError),
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("the server sent something that is not a video")]
    NoVideo,
    /// What is there would be lost.
    #[error("the site offers other parts this time")]
    OtherParts,
    /// Someone paused or removed it in another window.
    #[error("stopped")]
    Stopped,
}

impl From<Error> for JobError {
    fn from(error: Error) -> Self {
        Self::Call(error.into())
    }
}

impl JobError {
    /// Whether it may work the next time. The next try also gets new addresses from the site,
    /// because they expire.
    fn may_pass(&self) -> bool {
        match self {
            Self::Request(error) | Self::Call(CallError::Site(Error::Request(error))) => {
                !matches!(error, RequestError::NotAllowed(_) | RequestError::TooLarge)
            }
            Self::Call(CallError::TimedOut) | Self::NoVideo => true,
            _ => false,
        }
    }

    /// Whether this device has no network.
    fn is_offline(&self) -> bool {
        match self {
            Self::Request(RequestError::Network(why))
            | Self::Call(CallError::Site(Error::Request(RequestError::Network(why)))) => {
                why.starts_with(OFFLINE)
            }
            _ => false,
        }
    }

    /// Whether not even the site's page came. Servers for videos that don't answer are something else,
    /// because another stream may work.
    fn is_unreachable(&self) -> bool {
        use RequestError::{Network, TimedOut};
        matches!(
            self,
            Self::Call(
                CallError::TimedOut | CallError::Site(Error::Request(Network(_) | TimedOut))
            )
        )
    }

    /// An address can say what someone watches, and have their IP address. So it must not get into
    /// the log or the library.
    pub fn without_address(self) -> Self {
        match self {
            Self::Request(RequestError::NotAllowed(what))
            | Self::Call(CallError::Site(Error::Request(RequestError::NotAllowed(what)))) => {
                let url = Url::parse(&what).ok();
                // Only the end, because the rest of the name can have the IP address too.
                let host = url.as_ref().and_then(|url| url.domain()).map(|host| {
                    let start = host.rmatch_indices('.').nth(1).map_or(0, |(dot, _)| dot + 1);
                    &host[start..]
                });
                let host = host.unwrap_or("an address without a name").to_owned();
                RequestError::NotAllowed(host).into()
            }
            error => error,
        }
    }

    /// For people.
    fn explain(&self, site: &str) -> String {
        match self {
            Self::Call(error) => words::error(site, error),
            Self::Request(error) => words::error(site, &Error::Request(error.clone()).into()),
            Self::File(error) if error.kind() == std::io::ErrorKind::StorageFull => {
                l10n().disk_full()
            }
            Self::File(error) => l10n().download_not_written(error.to_string()),
            error => l10n().download_failed(site, error.to_string()),
        }
    }
}

/// Something that can be downloaded.
#[derive(Clone, Debug)]
struct Choice {
    hls: bool,
    height: u32,
    codec: Option<Codec>,
    url: String,
    audio: Option<String>,
    headers: Vec<Header>,
}

impl Choice {
    fn matches(&self, saved: &Saved) -> bool {
        (self.hls, self.height, codec_name(self.codec)) == (saved.hls, saved.height, &saved.codec)
    }
}

fn codec_name(codec: Option<Codec>) -> &'static str {
    match codec {
        Some(Codec::H264) => "h264",
        Some(Codec::H265) => "h265",
        Some(Codec::Vp9) => "vp9",
        Some(Codec::Av1) => "av1",
        None => "",
    }
}

pub async fn run(core: Core, job: Job) {
    let id = job.id;
    let parts = unfinished(&job.file);
    let site = core.site_name(&job.site).to_owned();
    let result = Running { core: core.clone(), job, choices: 0, others: 0 }.run().await;
    let result = match result {
        Ok(()) | Err(JobError::Stopped) => Ok(()),
        Err(error) => {
            log::warn!("{site}: a download failed: {error}");
            // Not worth keeping if nothing is in it.
            for part in &parts {
                if part.metadata().is_ok_and(|part| part.len() == 0) {
                    let _ = delete(part);
                }
            }
            core.library().fail_download(id, &error.explain(&site))
        }
    };
    if let Err(error) = result {
        log::error!("could not note the end of a download: {error}");
    }
}

struct Running {
    core: Core,
    job: Job,
    /// How many streams there are to choose from.
    choices: usize,
    /// How many times in a row the site didn't offer what is partly there.
    others: u32,
}

impl Running {
    async fn run(mut self) -> Result<(), JobError> {
        let parts = unfinished(&self.job.file);
        if let Some(folder) = self.job.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Another window of the app may be working on it.
        let lock = open(&parts[0])?;
        let mut waited = false;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => {
                    waited = true;
                    tokio::time::sleep(OTHER_WINDOW).await;
                }
                // Some file systems can't do this.
                Err(TryLockError::Error(_)) => break,
            }
        }
        if waited {
            let jobs = self.core.library().jobs()?;
            let job = jobs.into_iter().find(|job| job.id == self.job.id);
            self.job = job.ok_or(JobError::Stopped)?;
        }

        // For a file, the library only knows that it was begun.
        if let Some(Saved { hls: false, files, .. }) = &mut self.job.saved
            && let [file] = &mut files[..]
            && file.total.is_some()
        {
            file.bytes = lock.metadata()?.len();
        }

        let mut failures = 0;
        // Since when the site can't be reached, and how many tries that were.
        let mut unreachable: Option<(Instant, u32)> = None;
        // How many of the best choices don't work.
        let mut skip = 0;
        loop {
            let before = self.received();
            let error = match self.attempt(&parts, skip).await {
                Ok(()) => return Ok(()),
                Err(error) => error.without_address(),
            };
            if self.received() > before {
                (failures, self.others) = (0, 0);
            }
            if error.is_offline() {
                log::info!("a download waits for the network");
                self.core.0.downloads.interrupted(self.job.id, true);
                tokio::time::sleep(OFFLINE_PAUSE).await;
                while is_offline() {
                    tokio::time::sleep(OFFLINE_PAUSE).await;
                }
                unreachable = None;
                continue;
            }
            if error.is_unreachable() {
                let (since, tries) = unreachable.get_or_insert((Instant::now(), 0));
                if since.elapsed() >= MAX_UNREACHABLE {
                    return Err(error);
                }
                *tries += 1;
                let pause = Duration::from_secs(1 << (*tries).min(6)).min(MAX_PAUSE);
                log::info!("a download can't reach its site: {error}");
                self.core.0.downloads.interrupted(self.job.id, true);
                tokio::time::sleep(pause).await;
                continue;
            }
            unreachable = None;
            if matches!(error, JobError::OtherParts) {
                log::info!("a download has to try again: {error}");
                self.core.0.downloads.interrupted(self.job.id, false);
                tokio::time::sleep(PAUSE_FOR_SAME).await;
                continue;
            }
            let elsewhere = matches!(error, JobError::Request(RequestError::NotAllowed(_)));
            if elsewhere && self.received() == 0 && skip + 1 < self.choices {
                // Trying this one again would not help.
                log::warn!("a download has to use another stream: {error}");
                skip += 1;
                self.job.saved = None;
                continue;
            }
            failures += 1;
            if !error.may_pass() || failures == TRIES {
                return Err(error);
            }
            // New addresses didn't help, and there is nothing yet, so perhaps this one is broken.
            let refused = matches!(error, JobError::Request(RequestError::Status(400..500)));
            if self.received() == 0
                && failures > 1
                && (refused || matches!(error, JobError::NoVideo))
            {
                skip += 1;
                self.job.saved = None;
            }
            log::info!("a download has to try again: {error}");
            self.core.0.downloads.interrupted(self.job.id, false);
            tokio::time::sleep(Duration::from_secs(1 << failures)).await;
        }
    }

    fn received(&self) -> u64 {
        self.job.saved.iter().flat_map(|saved| &saved.files).map(|file| file.bytes).sum()
    }

    /// Whether to ask the site once more, instead of losing what is there.
    fn waits_for_same(&mut self) -> bool {
        let waits = self.received() > 0 && self.others < TRIES_FOR_SAME;
        self.others += u32::from(waits);
        waits
    }

    async fn attempt(&mut self, parts: &[PathBuf; 3], skip: usize) -> Result<(), JobError> {
        let site = self.core.media_site(&self.job.site).ok_or(CallError::NoPlugin)?;
        let video = self.core.video(&self.job.site, self.job.video.clone()).await?;
        let media = video.media.as_ref().map_err(Clone::clone)?;
        let mut choices = choices(&*site, &media.streams).await?;
        sort(&mut choices, self.job.max_height);
        self.choices = choices.len();
        for (index, Choice { hls, height, codec, .. }) in choices.iter().enumerate() {
            log::info!("{}: choice {index}: {height}p, {codec:?}, HLS: {hls}", self.job.site);
        }

        // Otherwise the parts would not fit to the ones that are there.
        let same = self.job.saved.as_ref();
        let same = same.and_then(|saved| choices.iter().find(|choice| choice.matches(saved)));
        let choice = match same {
            Some(same) => same.clone(),
            None if self.waits_for_same() => return Err(JobError::OtherParts),
            None => {
                let choice = choices.get(skip.min(choices.len().saturating_sub(1)));
                let choice = choice.ok_or(Error::SiteChanged("no streams".into()))?.clone();
                self.job.saved = Some(Saved {
                    hls: choice.hls,
                    height: choice.height,
                    codec: codec_name(choice.codec).into(),
                    files: vec![],
                });
                self.save()?;
                choice
            }
        };
        if choice.hls {
            self.get_hls(&*site, choice, parts).await?;
        } else {
            self.get_file(&*site, &choice, &parts[0]).await?;
        }
        self.finish(&video, parts).await
    }

    fn save(&self) -> Result<(), JobError> {
        let Some(saved) = &self.job.saved else { return Ok(()) };
        match self.core.library().save_download(self.job.id, saved)? {
            true => Ok(()),
            false => Err(JobError::Stopped),
        }
    }

    fn files(&mut self, count: usize) -> &mut [SavedFile] {
        let files = &mut self.job.saved.get_or_insert_default().files;
        files.resize_with(count, SavedFile::default);
        files
    }

    async fn get_file(
        &mut self,
        site: &dyn Site,
        choice: &Choice,
        path: &Path,
    ) -> Result<(), JobError> {
        let mut file = open(path)?;
        let there = file.metadata()?.len();
        let saved = self.files(1)[0];
        // Only what belongs to this download counts.
        let mut start = if saved.total.is_some() { there } else { 0 };
        if start > 0 && Some(start) == saved.total {
            self.files(1)[0].bytes = start;
            return Ok(());
        }
        let mut headers = choice.headers.clone();
        if start > 0 {
            headers.push(Header { name: "range".into(), value: format!("bytes={start}-") });
        }
        let (_, mut response) = site.open(&choice.url, &headers).await?;
        let length = response.header("content-length").and_then(|length| length.parse().ok());
        let total = match response.status {
            // `bytes 100-199/200`
            206 => {
                let range = response.header("content-range").and_then(|r| r.strip_prefix("bytes "));
                let (range, total) = range.and_then(|r| r.split_once('/')).unwrap_or_default();
                let from = range.split('-').next().and_then(|from| from.parse().ok());
                let total = total.parse().ok();
                if from != Some(start) || saved.total != total {
                    return self.start_again(&file);
                }
                total
            }
            // The server has no ranges, or not yet.
            200 => {
                start = 0;
                length
            }
            // The file has changed.
            416 => return self.start_again(&file),
            status => return Err(RequestError::Status(status).into()),
        };
        file.set_len(start)?;
        file.seek(SeekFrom::Start(start))?;
        self.files(1)[0] = SavedFile { bytes: start, total, ..SavedFile::default() };
        self.save()?;

        let mut received = start;
        let mut checked = false;
        while let Some(piece) = response.body.next().await {
            file.write_all(&piece?)?;
            received = file.stream_position()?;
            self.files(1)[0].bytes = received;
            if !checked && received >= kind::START as u64 {
                // Some servers answer with a page that says what is wrong.
                let kind = Kind::of_file(&mut file)?;
                file.seek(SeekFrom::End(0))?;
                if kind.is_none() {
                    file.set_len(0)?;
                    self.files(1)[0] = SavedFile::default();
                    return Err(JobError::NoVideo);
                }
                checked = true;
            }
            let progress = total.map(|total| received as f32 / total.max(1) as f32);
            self.core.0.downloads.progress(self.job.id, received, total, progress);
        }
        if !checked || total.is_some_and(|total| received < total) {
            return Err(RequestError::Network("the connection ended too early".into()).into());
        }
        self.save()
    }

    /// Forgets what is there, because it doesn't fit to what the server has.
    fn start_again(&mut self, file: &File) -> Result<(), JobError> {
        file.set_len(0)?;
        self.files(1)[0] = SavedFile::default();
        self.save()?;
        Err(RequestError::Network("the file has changed".into()).into())
    }

    async fn get_hls(
        &mut self,
        site: &dyn Site,
        choice: Choice,
        paths: &[PathBuf; 3],
    ) -> Result<(), JobError> {
        let (mut url, mut audio) = (choice.url, choice.audio);
        let mut playlists = Vec::new();
        let first = match playlist(site, &url, &choice.headers).await? {
            Playlist::Parts(parts) => parts,
            // Some sites have a list with one quality for each quality.
            Playlist::Main(variants) => {
                let best = variants.into_iter().max_by_key(|variant| variant.bandwidth);
                let best = best.ok_or(HlsError::NoPlaylist)?;
                (url, audio) = (best.url.into(), best.audio.map(Into::into));
                parts(site, &url, &choice.headers).await?
            }
        };
        playlists.push(first);
        if let Some(audio) = audio {
            playlists.push(parts(site, &audio, &choice.headers).await?);
        }

        let count = playlists.len();
        let fits = |(playlist, saved): (&Parts, &SavedFile)| {
            saved.parts == 0 || saved.playlist == (playlist.parts.len(), playlist.milliseconds)
        };
        let saved = self.job.saved.iter().flat_map(|saved| &saved.files);
        if !playlists.iter().zip(saved).all(fits) && self.waits_for_same() {
            return Err(JobError::OtherParts);
        }
        for (index, playlist) in playlists.iter().enumerate() {
            let kind = (playlist.parts.len(), playlist.milliseconds);
            let saved = &mut self.files(count)[index];
            if saved.playlist != kind {
                *saved = SavedFile { playlist: kind, ..SavedFile::default() };
            }
        }
        self.save()?;
        let all: usize = playlists.iter().map(|playlist| playlist.parts.len()).sum();
        for (index, playlist) in playlists.iter().enumerate() {
            let mut file = open(&paths[index])?;
            let saved = &mut self.files(count)[index];
            if file.metadata()?.len() < saved.bytes {
                *saved = SavedFile { playlist: saved.playlist, ..SavedFile::default() };
            }
            // The rest is from a part that did not arrive completely.
            file.set_len(saved.bytes)?;
            file.seek(SeekFrom::End(0))?;
            let headers = &choice.headers;
            let rest = playlist.parts[saved.parts..].iter().cloned();
            let rest = rest.map(|part| async move { get_part(site, &part, headers).await });
            let mut rest = futures_util::stream::iter(rest).buffered(PARTS_AT_ONCE);
            while let Some(part) = rest.try_next().await? {
                file.write_all(&part)?;
                let saved = &mut self.files(count)[index];
                saved.parts += 1;
                saved.bytes += part.len() as u64;
                self.save()?;
                let done: usize = self.files(count).iter().map(|file| file.parts).sum();
                let progress = done as f32 / all as f32;
                let received = self.received();
                let total = (received as f64 / f64::from(progress)) as u64;
                let downloads = &self.core.0.downloads;
                downloads.progress(self.job.id, received, Some(total), Some(progress));
            }
        }
        Ok(())
    }

    /// Makes the finished file.
    async fn finish(&mut self, video: &Video, paths: &[PathBuf; 3]) -> Result<(), JobError> {
        self.core.0.downloads.finishing(self.job.id);
        let picture = SiteVideo { site: self.job.site.clone(), item: video.item.clone() };
        let picture = match picture.item.thumbnail {
            Some(_) => self.core.thumbnail(&picture).await.ok(),
            None => None,
        };

        let saved = self.job.saved.clone().unwrap_or_default();
        let (paths, video) = (paths.clone(), video.clone());
        // Dropping this stops the work below.
        let stop = Stop(Arc::default());
        let stopped = stop.0.clone();
        let work = tokio::task::spawn_blocking(move || -> Result<(PathBuf, Kind), JobError> {
            let [_, _, joined] = &paths;
            let file = if saved.hls {
                // Not into the file of an earlier try that has not noticed yet that it is over.
                delete(joined)?;
                join::join(&paths[..saved.files.len().max(1)], joined, &stopped)?;
                joined
            } else {
                &paths[0]
            };
            let kind = Kind::of_file(&mut File::open(file)?)?.ok_or(JobError::NoVideo)?;
            if kind.has_tags()
                && let Err(error) = tags::write(file, &video, picture)
            {
                // The video is fine without.
                log::warn!("could not write the title into a file: {error}");
            }
            File::open(file)?.sync_all()?;
            Ok((file.clone(), kind))
        });
        let (done, kind) = work.await.map_err(std::io::Error::other)??;

        // Until now, nobody knew what kind of file it is.
        let mut target = self.job.file.with_extension(kind.extension());
        let mut number = 1;
        // Someone may have put another file there.
        while target.exists() {
            number += 1;
            let name = self.job.file.file_stem().unwrap_or_default().to_string_lossy();
            target.set_file_name(format!("{name} ({number}).{}", kind.extension()));
        }
        std::fs::rename(done, &target)?;
        for part in unfinished(&self.job.file) {
            delete(&part)?;
        }
        let size = target.metadata()?.len();
        if !self.core.library().finish_download(self.job.id, &target, size)? {
            delete(&target)?;
        }
        Ok(())
    }
}

struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// Opens a file, or creates it.
fn open(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

/// Everything that a site offers. Gets the playlists that have several qualities.
async fn choices(site: &dyn Site, streams: &[Stream]) -> Result<Vec<Choice>, JobError> {
    let mut choices = Vec::new();
    let mut problem = None;
    for stream in streams {
        let choice = |height, codec: Option<Codec>, url: String, audio| Choice {
            hls: stream.protocol == Protocol::Hls,
            height,
            codec: codec.or(stream.codec),
            url,
            audio,
            headers: stream.headers.clone(),
        };
        match stream.quality {
            Quality::Height(height) => {
                choices.push(choice(height, None, stream.url.clone(), None));
            }
            // We made it out of others that are here too.
            Quality::Adaptive if stream.url.starts_with("data:") => {}
            Quality::Adaptive => match playlist(site, &stream.url, &stream.headers).await {
                Ok(Playlist::Main(variants)) => {
                    for Variant { url, height, codec, audio, .. } in best_of_each(variants) {
                        let audio = audio.map(Into::into);
                        choices.push(choice(height.unwrap_or(0), codec, url.into(), audio));
                    }
                }
                Ok(Playlist::Parts(_)) => choices.push(choice(0, None, stream.url.clone(), None)),
                Err(error) => {
                    let error = error.without_address();
                    log::warn!("a playlist with several qualities doesn't work: {error}");
                    problem = Some(error);
                }
            },
        }
    }
    match problem {
        // Something better may be missing.
        Some(error) if choices.is_empty() || error.may_pass() => Err(error),
        _ => Ok(choices),
    }
}

/// Some playlists have the same quality several times, from different servers or with less data.
fn best_of_each(mut variants: Vec<Variant>) -> Vec<Variant> {
    variants.sort_by_key(|variant| std::cmp::Reverse((variant.height, variant.bandwidth)));
    let mut seen = Vec::new();
    variants.retain(|variant| {
        let new = !seen.contains(&(variant.height, variant.codec));
        seen.push((variant.height, variant.codec));
        new
    });
    variants
}

/// The best first. With a limit, that is the best one that is not better than it, and after those
/// come the others, the worst first.
fn sort(choices: &mut [Choice], max_height: Option<u32>) {
    let max = max_height.unwrap_or(u32::MAX);
    choices.sort_by_key(|choice| {
        let above = choice.height > max;
        let height = if above { choice.height } else { u32::MAX - choice.height };
        // Files need no joining, and AV1 looks better in the same size.
        (above, height, choice.hls, choice.codec != Some(Codec::Av1))
    });
}

pub async fn playlist(
    site: &dyn Site,
    url: &str,
    headers: &[Header],
) -> Result<Playlist, JobError> {
    let (url, response) = site.open(url, headers).await?;
    let text = body(response, MAX_BODY).await?;
    let url = Url::parse(&url).map_err(|_| RequestError::NotAllowed(url))?;
    Ok(hls::parse(&url, &String::from_utf8_lossy(&text))?)
}

pub async fn parts(site: &dyn Site, url: &str, headers: &[Header]) -> Result<Parts, JobError> {
    match playlist(site, url, headers).await? {
        Playlist::Parts(parts) => Ok(parts),
        Playlist::Main(_) => Err(HlsError::NoPlaylist.into()),
    }
}

pub async fn get_part(
    site: &dyn Site,
    part: &Part,
    headers: &[Header],
) -> Result<Vec<u8>, JobError> {
    let mut headers = headers.to_vec();
    if let Some(range) = &part.range {
        let value = format!("bytes={}-{}", range.start, range.end.saturating_sub(1));
        headers.push(Header { name: "range".into(), value });
    }
    let (_, response) = site.open(part.url.as_str(), &headers).await?;
    let whole = response.status == 200;
    let mut bytes = body(response, MAX_PART).await?;
    if let (Some(range), true) = (&part.range, whole) {
        // The server has no ranges.
        bytes.truncate(usize::try_from(range.end).unwrap_or(usize::MAX));
        bytes.drain(..bytes.len().min(usize::try_from(range.start).unwrap_or(usize::MAX)));
    }
    Ok(bytes)
}

async fn body(response: Response, max: usize) -> Result<Vec<u8>, RequestError> {
    match response.status {
        200 | 206 => {
            let length = response.header("content-length").and_then(|length| length.parse().ok());
            // It counts the compressed bytes.
            let length = length.filter(|_| response.header("content-encoding").is_none());
            let bytes = response.body.read(max).await?;
            if length.is_some_and(|length: usize| bytes.len() < length) {
                return Err(RequestError::Network("the connection ended too early".into()));
            }
            Ok(bytes)
        }
        status => Err(RequestError::Status(status)),
    }
}
