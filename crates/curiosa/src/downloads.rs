//! The page with the downloads.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use curiosa_core::{Core, Download, DownloadId, DownloadState, SiteVideo};
use gstreamer::glib;
use iced::widget::{column, container, row, text};
use iced::{Center, Fill, padding};

use crate::card::{self, Names};
use crate::pictures::Pictures;
use crate::{Element, look, watch, words};

#[derive(Debug, Clone)]
pub enum Message {
    Pause(DownloadId),
    PauseAll,
    /// Also tries again.
    Resume(DownloadId),
    ResumeAll,
    /// Removes an unfinished one.
    Cancel(DownloadId),
    /// Asks what happens to a finished file, or stops asking.
    Ask(Option<DownloadId>),
    Remove {
        id: DownloadId,
        delete: bool,
    },
    /// Opens the folder with this file, or the one for all downloads.
    Show(Option<PathBuf>),
}

#[derive(Default)]
pub struct Downloads {
    pub scroll: f32,
    rows: Vec<(Download, Arc<SiteVideo>)>,
    asking: Option<DownloadId>,
}

/// Where downloads go if the settings have no folder.
pub fn usual_folder() -> PathBuf {
    let videos = glib::user_special_dir(glib::UserDirectory::Videos);
    videos.unwrap_or_else(|| glib::home_dir().join("Videos")).join("Curiosa")
}

/// Where downloads go.
pub fn folder(core: &Core) -> PathBuf {
    core.library().settings().download_folder.unwrap_or_else(usual_folder)
}

fn is_active(state: &DownloadState) -> bool {
    matches!(state, DownloadState::Waiting | DownloadState::Running { .. })
}

impl Downloads {
    pub fn refresh(&mut self, core: &Core) {
        let Some(downloads) = watch::log_problem(core.downloads()) else { return };
        // The cards stay the same, or their pictures would be loaded again with every change.
        let before = std::mem::take(&mut self.rows).into_iter();
        let mut before: Vec<_> = before.map(|(_, card)| card).collect();
        let rows = downloads.into_iter().map(|download| {
            let same = before.iter().position(|card| **card == download.video);
            let card = same.map(|index| before.swap_remove(index));
            let card = card.unwrap_or_else(|| Arc::new(download.video.clone()));
            (download, card)
        });
        self.rows = rows.collect();
    }

    pub fn update(&mut self, message: Message, core: &Core) {
        let result = match message {
            Message::Pause(id) => core.pause_download(id),
            Message::PauseAll => {
                let mut active = self.rows.iter().filter(|(row, _)| is_active(&row.state));
                active.try_for_each(|(row, _)| core.pause_download(row.id))
            }
            Message::Resume(id) => core.resume_download(id),
            Message::ResumeAll => {
                let mut paused =
                    self.rows.iter().filter(|(row, _)| row.state == DownloadState::Paused);
                paused.try_for_each(|(row, _)| core.resume_download(row.id))
            }
            Message::Cancel(id) => core.remove_download(id, false),
            Message::Ask(id) => {
                self.asking = id;
                Ok(())
            }
            Message::Remove { id, delete } => {
                self.asking = None;
                core.remove_download(id, delete)
            }
            Message::Show(file) => {
                let of_file = file.as_ref().and_then(|file| file.parent());
                show_folder(of_file.map_or_else(|| folder(core), Into::into));
                Ok(())
            }
        };
        watch::log_problem(result);
        self.refresh(core);
    }

    pub fn view<'a>(&'a self, names: &'a Names, pictures: &'a Pictures) -> Element<'a> {
        let button = |words, press| {
            look::filled(words, look::MEDIUM).style(look::secondary).on_press(message(press))
        };
        let any =
            |test: fn(&DownloadState) -> bool| self.rows.iter().any(|(row, _)| test(&row.state));
        let all = if any(is_active) {
            Some(button("Pause all", Message::PauseAll))
        } else {
            any(|state| *state == DownloadState::Paused)
                .then(|| button("Resume all", Message::ResumeAll))
        };
        let head = row![container(look::heading("Downloads", 30.0)).width(Fill)]
            .push(all)
            .push(button("Open folder", Message::Show(None)))
            .spacing(16)
            .align_y(Center);
        let list = |title, done: bool| {
            let rows = self.rows.iter();
            let mut rows =
                rows.filter(move |(row, _)| (row.state == DownloadState::Done) == done).peekable();
            rows.peek().is_some().then(|| {
                let rows = rows.map(|(download, card)| self.row(download, card, names, pictures));
                let title = container(look::heading(title, 22.0)).padding(padding::top(10));
                column![title, column(rows).spacing(16)].spacing(12)
            })
        };
        let empty = self.rows.is_empty().then(|| {
            text("The page of every video has a button to download it.").style(text::secondary)
        });
        column![head, list("In the queue", false), list("Finished", true), empty]
            .spacing(16)
            .padding(padding::vertical(18))
            .into()
    }

    fn row<'a>(
        &'a self,
        download: &'a Download,
        card: &'a Arc<SiteVideo>,
        names: &'a Names,
        pictures: &'a Pictures,
    ) -> Element<'a> {
        let id = download.id;
        let button = |words, press| look::words_button(words).on_press(message(press));
        let cancel = || button("Cancel", Message::Cancel(id));
        let buttons = match &download.state {
            DownloadState::Waiting | DownloadState::Running { .. } => {
                row![button("Pause", Message::Pause(id)), cancel()]
            }
            DownloadState::Finishing => row![cancel()],
            DownloadState::Paused => row![button("Resume", Message::Resume(id)), cancel()],
            DownloadState::Failed(_) => row![button("Try again", Message::Resume(id)), cancel()],
            DownloadState::Done => row![
                look::words_button("Play").on_press(crate::Message::Open(card.clone())),
                button("Show file", Message::Show(Some(download.file.clone()))),
                button("Delete…", Message::Ask(Some(id))),
            ],
        };
        let failed = matches!(download.state, DownloadState::Failed(_));
        let state =
            text(describe(download)).style(if failed { text::warning } else { text::secondary });
        let progress = match download.state {
            DownloadState::Running { progress, .. } => progress,
            DownloadState::Finishing => Some(1.0),
            _ => None,
        };
        let bar = progress.map(|progress| container(look::progress(progress)).max_width(480));
        let more = column![state, bar].spacing(6).into();
        let video = card::line(card, false, Some(more), names, pictures);
        let line = row![video, buttons.spacing(16)].spacing(16).align_y(Center);
        let asking = (self.asking == Some(id)).then(|| {
            let words = text("Delete the file too?").font(look::BOLD).width(Fill);
            let remove = |delete| Message::Remove { id, delete };
            let delete = look::filled("Delete the file", look::BOLD)
                .style(look::primary)
                .on_press(message(remove(true)));
            let content = row![
                words,
                button("Cancel", Message::Ask(None)),
                button("Only remove it from the list", remove(false)),
                delete,
            ];
            container(content.spacing(18).align_y(Center)).padding([6, 16]).style(look::panel)
        });
        column![line, asking].spacing(8).into()
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Downloads(message)
}

fn describe(download: &Download) -> String {
    let quality = download.height.map(|height| format!(" in {height}p")).unwrap_or_default();
    let size = download.size.map(bytes);
    match &download.state {
        DownloadState::Waiting => "Waiting".into(),
        DownloadState::Running { received: 0, .. } => "Starting".into(),
        DownloadState::Running { received, remaining, .. } => {
            let received = bytes(*received);
            let of = size.map(|size| format!(" of {size}")).unwrap_or_default();
            let left = remaining
                .as_ref()
                .map(|seconds| format!(", {} left", words::length(Duration::from_secs(*seconds))))
                .unwrap_or_default();
            format!("{received}{of}{quality}{left}")
        }
        DownloadState::Finishing => "Joining its parts into one file".into(),
        DownloadState::Paused => "Paused".into(),
        DownloadState::Failed(why) => why.clone(),
        DownloadState::Done => {
            let name = download.file.extension().map(|name| name.to_string_lossy().to_uppercase());
            let size = size.map(|size| format!(", {size}")).unwrap_or_default();
            format!("{}{quality}{size}", name.unwrap_or_else(|| "Finished".into()))
        }
    }
}

/// `640 MB` or `1.9 GB`.
fn bytes(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    match bytes / MB {
        0 => format!("{} KB", bytes / 1000),
        megabytes @ ..1000 => format!("{megabytes} MB"),
        megabytes => format!("{}.{} GB", megabytes / 1000, megabytes / 100 % 10),
    }
}

/// Opens a folder, which may not exist yet.
fn show_folder(folder: PathBuf) {
    match std::fs::create_dir_all(&folder) {
        Ok(()) => show(folder),
        Err(error) => log::warn!("could not create the folder: {error}"),
    }
}

/// Opens a folder or an address in the program that the desktop has for that.
pub fn show(what: impl AsRef<std::ffi::OsStr> + Send + 'static) {
    std::thread::spawn(move || match std::process::Command::new("xdg-open").arg(&what).status() {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("xdg-open: {status}"),
        Err(error) => log::warn!("xdg-open: {error}"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!(bytes(5_300), "5 KB");
        assert_eq!(bytes(640_900_000), "640 MB");
        assert_eq!(bytes(1_950_000_000), "1.9 GB");
    }
}
