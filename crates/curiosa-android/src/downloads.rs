//! The downloads, and running them.

use std::sync::Arc;

use curiosa_core::{Download, DownloadId, DownloadState, words};

use crate::core::{Core, Problem};
use crate::known::{Known, Rows, VideoRow};
use crate::run::{Listener, Stop, log_problem, run, start};

/// A video that someone downloads, or has downloaded.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DownloadRow {
    /// For the calls of [`Downloads`].
    pub id: i64,
    /// Which one.
    pub video: VideoRow,
    /// Whether it waits, runs or is done.
    pub stage: Stage,
    /// The same with details, or what went wrong.
    pub state: String,
    /// From 0 to 1, while it runs.
    pub progress: Option<f32>,
    /// For the button on the page of the video.
    pub button: DownloadButton,
    /// The finished file.
    pub file: Option<String>,
}

/// What a download does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Stage {
    /// It loads, or waits for its turn.
    Active,
    /// Its parts are being joined, so it can't be paused.
    Finishing,
    /// Someone paused it.
    Paused,
    /// It doesn't go on by itself.
    Failed,
    /// The file is there.
    Done,
}

/// The button to download a video.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DownloadButton {
    /// What it says.
    pub words: String,
    /// Whether pressing it does something.
    pub works: bool,
}

/// All downloads. There is one of these for the whole app.
#[derive(uniffi::Object)]
pub struct Downloads {
    core: curiosa_core::Core,
    known: Arc<Known>,
    _following: Stop,
}

#[uniffi::export]
impl Core {
    /// Reads the downloads, and tells when they change.
    pub fn downloads(&self, listener: Arc<dyn Listener>) -> Arc<Downloads> {
        let mut changes = self.core.download_changes();
        let following = start(async move {
            loop {
                changes.next().await;
                listener.changed();
            }
        });
        let (core, known) = (self.core.clone(), self.known.clone());
        Arc::new(Downloads { core, known, _following: following })
    }

    /// Does the downloads until it is cancelled. Only one call does something at a time.
    pub async fn run_downloads(&self) {
        run(self.core.run_downloads()).await;
    }
}

#[uniffi::export]
impl Downloads {
    /// All of them, the newest first.
    pub fn read(&self) -> Vec<DownloadRow> {
        let maker = Rows::new(&self.core);
        let keeps = !self.core.library().incognito();
        let rows = self.all().into_iter().map(|download| {
            let video = Arc::new(download.video.clone());
            self.known.add_from_library(&video);
            let (words, works) = words::download_button(Some(&download));
            let is_done = download.state == DownloadState::Done;
            DownloadRow {
                id: download.id.0,
                video: maker.row(&video),
                stage: match download.state {
                    DownloadState::Waiting | DownloadState::Running { .. } => Stage::Active,
                    DownloadState::Finishing => Stage::Finishing,
                    DownloadState::Paused => Stage::Paused,
                    DownloadState::Failed(_) => Stage::Failed,
                    DownloadState::Done => Stage::Done,
                },
                state: words::download(&download),
                progress: match download.state {
                    DownloadState::Running { progress, .. } => progress,
                    DownloadState::Finishing => Some(1.0),
                    _ => None,
                },
                button: DownloadButton { words, works: works && keeps },
                file: is_done.then(|| download.file.to_string_lossy().into_owned()),
            }
        });
        rows.collect()
    }

    /// Stops one, and keeps what is there.
    pub fn pause(&self, id: i64) -> Result<(), Problem> {
        Ok(self.core.pause_download(DownloadId(id))?)
    }

    /// Carries on, or tries again.
    pub fn resume(&self, id: i64) -> Result<(), Problem> {
        Ok(self.core.resume_download(DownloadId(id))?)
    }

    /// Stops all.
    pub fn pause_all(&self) -> Result<(), Problem> {
        for download in self.all() {
            if matches!(download.state, DownloadState::Waiting | DownloadState::Running { .. }) {
                self.core.pause_download(download.id)?;
            }
        }
        Ok(())
    }

    /// Carries on with all that are paused.
    pub fn resume_all(&self) -> Result<(), Problem> {
        for download in self.all() {
            if download.state == DownloadState::Paused {
                self.core.resume_download(download.id)?;
            }
        }
        Ok(())
    }

    /// Takes one off the list, with its file. Nobody could find the file without the list.
    pub fn remove(&self, id: i64) -> Result<(), Problem> {
        Ok(self.core.remove_download(DownloadId(id), true)?)
    }
}

impl Downloads {
    fn all(&self) -> Vec<Download> {
        log_problem(self.core.downloads()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Changes};
    use crate::watch::{PlayError, State};

    #[test]
    fn a_download_plays_from_its_file() {
        let core = Arc::new(made_up::core());
        let changes = Changes::default();
        let downloads = core.downloads(changes.listener());
        let page = Changes::default();
        let watch = core.watch("alpha".into(), "a-3".into(), page.listener());
        page.wait(|| watch.read().url);
        watch.download().unwrap();
        let row = downloads.read().remove(0);
        assert_eq!((row.stage, row.button.works), (Stage::Active, false));
        assert_eq!(row.button.words, "Waiting to download");

        downloads.pause_all().unwrap();
        assert_eq!(downloads.read()[0].stage, Stage::Paused);
        downloads.resume(row.id).unwrap();
        let running = core.clone();
        let _run = start(async move { running.run_downloads().await });
        let done = changes.wait(|| {
            let row = downloads.read().remove(0);
            assert_ne!(row.stage, Stage::Failed, "{}", row.state);
            (row.stage == Stage::Done).then_some(row)
        });
        assert_eq!(done.button.words, "Downloaded");
        assert!(done.state.starts_with("MP4"), "{}", done.state);

        // It doesn't wait for the site then.
        let watch = core.watch("alpha".into(), "a-3".into(), page.listener());
        assert_eq!(watch.read().state, State::Ready);
        let play = watch.start().unwrap();
        assert!(play.stream.is_none() && play.url.starts_with("file:///"), "{}", play.url);
        assert_eq!(watch.read().qualities[0].name, "Downloaded");
        // If the file is broken, the site still has the video.
        let next = watch.failed(PlayError::Damaged).unwrap_or_else(|| {
            page.wait(|| watch.read().url);
            watch.start().unwrap()
        });
        assert_eq!(next.stream, Some(0));

        downloads.remove(done.id).unwrap();
        assert!(downloads.read().is_empty());
        assert!(!std::path::Path::new(&done.file.unwrap()).exists());
    }
}
