//! Downloads: the queue, and what each one does.

pub(crate) mod hls;
pub(crate) mod job;
pub(crate) mod join;
mod kind;
mod tags;

pub(crate) use job::JobError;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::{AbortHandle, abortable};
use futures_util::stream::FuturesUnordered;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::library::{Download, DownloadId, DownloadState};
use crate::{Core, LibraryError, SiteVideo};

/// What the apps see changes at most this often.
const TICK: Duration = Duration::from_millis(500);

/// The state of the downloads that is not in the library.
pub struct Downloads {
    live: Mutex<HashMap<DownloadId, Live>>,
    /// For the apps.
    changed: watch::Sender<()>,
    /// For the queue, when someone adds, pauses or removes something.
    queue: watch::Sender<()>,
    running: tokio::sync::Mutex<()>,
}

/// A running download.
struct Live {
    received: u64,
    total: Option<u64>,
    /// From 0 to 1.
    progress: Option<f32>,
    finishing: bool,
    /// Whether it waits until the site can be reached again.
    interrupted: bool,
    /// In bytes per second.
    speed: f64,
    /// When the speed was measured, and what was there. Nothing before the first data, and after a break.
    measured: Option<(Instant, u64)>,
    abort: AbortHandle,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            live: Mutex::default(),
            changed: watch::Sender::new(()),
            queue: watch::Sender::new(()),
            running: tokio::sync::Mutex::default(),
        }
    }
}

impl Downloads {
    fn live(&self) -> MutexGuard<'_, HashMap<DownloadId, Live>> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn changed(&self) {
        self.changed.send_replace(());
        self.queue.send_replace(());
    }

    /// Notes how much is there. `total` can be an estimate.
    fn progress(&self, id: DownloadId, received: u64, total: Option<u64>, progress: Option<f32>) {
        let mut live = self.live();
        let Some(live) = live.get_mut(&id) else { return };
        live.interrupted = false;
        // After a break, what was there before says nothing about the speed.
        let measured = live.measured.filter(|_| received >= live.received);
        (live.received, live.total, live.progress) = (received, total, progress);
        let Some((time, before)) = measured else {
            live.measured = Some((Instant::now(), received));
            self.changed.send_replace(());
            return;
        };
        let elapsed = time.elapsed();
        if elapsed < TICK {
            return;
        }
        let speed = (received - before) as f64 / elapsed.as_secs_f64();
        // Smooth, because parts arrive in bursts.
        let weight = if live.speed == 0.0 { 1.0 } else { (elapsed.as_secs_f64() / 5.0).min(1.0) };
        live.speed += (speed - live.speed) * weight;
        live.measured = Some((Instant::now(), received));
        self.changed.send_replace(());
    }

    /// Notes that nothing comes for a while. `unreachable` is for people, and says that it is because of the
    /// connection.
    fn interrupted(&self, id: DownloadId, unreachable: bool) {
        if let Some(live) = self.live().get_mut(&id) {
            (live.interrupted, live.speed, live.measured) = (unreachable, 0.0, None);
        }
        self.changed.send_replace(());
    }

    fn finishing(&self, id: DownloadId) {
        if let Some(live) = self.live().get_mut(&id) {
            live.finishing = true;
        }
        self.changed.send_replace(());
    }
}

/// Stops everything when the queue does.
struct StopAll<'a>(&'a Downloads);

impl Drop for StopAll<'_> {
    fn drop(&mut self) {
        self.0.live().clear();
        self.0.changed.send_replace(());
    }
}

/// Tells when downloads change. See [`Core::download_changes`].
#[derive(Clone, Debug)]
pub struct DownloadChanges(watch::Receiver<()>);

impl DownloadChanges {
    /// Waits for the next change, which can also be progress. Changes during the time between two
    /// calls count as one, and progress alone comes at most twice in a second for each download.
    pub async fn next(&mut self) {
        // The sender lives as long as the core. If that is gone, nothing changes any more.
        if self.0.changed().await.is_err() {
            std::future::pending().await
        }
    }
}

impl Core {
    /// Adds a video to the downloads, in the quality from the settings. If it is there already, it
    /// carries on, or starts again if its file was deleted.
    ///
    /// `usual` is the folder if the settings have none. [`run_downloads`](Self::run_downloads) does
    /// the rest. Fails if the library is incognito, because a file is a trace too.
    pub fn download(&self, video: &SiteVideo, usual: &Path) -> Result<DownloadId, LibraryError> {
        let settings = self.library().settings();
        let folder = settings.download_folder.as_deref().unwrap_or(usual);
        let id = self.library().add_download(video, folder, settings.download_height)?;
        self.0.downloads.changed();
        Ok(id)
    }

    /// All downloads with their progress, the newest first.
    pub fn downloads(&self) -> Result<Vec<Download>, LibraryError> {
        let mut downloads = self.library().downloads()?;
        let live = self.0.downloads.live();
        for download in &mut downloads {
            let Some(live) = live.get(&download.id) else { continue };
            if download.state != DownloadState::Waiting {
                continue;
            }
            download.size = live.total;
            download.state = if live.finishing {
                DownloadState::Finishing
            } else {
                let left = live.total.map(|total| total.saturating_sub(live.received));
                let remaining = left.filter(|_| live.speed >= 1.0);
                DownloadState::Running {
                    received: live.received,
                    progress: live.progress,
                    speed: live.speed as u64,
                    interrupted: live.interrupted,
                    remaining: remaining.map(|left| (left as f64 / live.speed).ceil() as u64),
                }
            };
        }
        Ok(downloads)
    }

    /// Tells an app when to ask for the [`downloads`](Self::downloads) again.
    pub fn download_changes(&self) -> DownloadChanges {
        DownloadChanges(self.0.downloads.changed.subscribe())
    }

    /// Stops a download that is not finished. What is there stays.
    pub fn pause_download(&self, id: DownloadId) -> Result<(), LibraryError> {
        self.library().pause(id)?;
        self.stop(id);
        Ok(())
    }

    /// Carries on with a download that is paused or has failed.
    pub fn resume_download(&self, id: DownloadId) -> Result<(), LibraryError> {
        self.library().resume(id)?;
        self.0.downloads.changed();
        Ok(())
    }

    /// Takes a download off the list. What is there of an unfinished one is deleted, and a finished
    /// file only if `delete_file` says so.
    pub fn remove_download(&self, id: DownloadId, delete_file: bool) -> Result<(), LibraryError> {
        let removed = self.library().remove_download(id)?;
        self.stop(id);
        if let Some((file, finished)) = removed {
            if finished && delete_file {
                delete(&file)?;
            }
            for part in unfinished(&file) {
                delete(&part)?;
            }
        }
        Ok(())
    }

    /// Does the downloads, now and whenever there are more. An app has to run this somewhere, once.
    /// It never ends, and dropping it stops them until the next time.
    ///
    /// Needs a Tokio runtime.
    pub fn run_downloads(&self) -> impl Future<Output = ()> + Send + use<> {
        let core = self.clone();
        async move {
            let downloads = &core.0.downloads;
            let _only = downloads.running.lock().await;
            let _stop = StopAll(downloads);
            let mut queue = downloads.queue.subscribe();
            let mut jobs = FuturesUnordered::new();
            loop {
                queue.borrow_and_update();
                let waiting = core.library().jobs().unwrap_or_else(|error| {
                    log::error!("could not read the downloads: {error}");
                    vec![]
                });
                let most = core.library().settings().downloads_at_once.max(1);
                for job in waiting {
                    let mut live = downloads.live();
                    if jobs.len() >= most {
                        break;
                    }
                    if live.contains_key(&job.id) {
                        continue;
                    }
                    let id = job.id;
                    let (run, abort) = abortable(job::run(core.clone(), job));
                    live.insert(id, Live::new(abort));
                    jobs.push(async move {
                        // It fails if someone stopped it.
                        let _ = run.await;
                        id
                    });
                }
                downloads.changed.send_replace(());
                tokio::select! {
                    // The sender is in the core.
                    _ = queue.changed() => {}
                    Some(id) = jobs.next() => {
                        downloads.live().remove(&id);
                    }
                }
            }
        }
    }

    fn stop(&self, id: DownloadId) {
        if let Some(live) = self.0.downloads.live().get(&id) {
            live.abort.abort();
        }
        self.0.downloads.changed();
    }
}

impl Live {
    fn new(abort: AbortHandle) -> Self {
        Self {
            received: 0,
            total: None,
            progress: None,
            finishing: false,
            interrupted: false,
            speed: 0.0,
            measured: None,
            abort,
        }
    }
}

/// The hidden files next to the finished one: the picture, the sound if it is separate, and both
/// joined.
fn unfinished(file: &Path) -> [PathBuf; 3] {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    ["part", "sound.part", "joined"].map(|ending| file.with_file_name(format!(".{name}.{ending}")))
}

fn delete(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
