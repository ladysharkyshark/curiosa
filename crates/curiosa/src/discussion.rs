//! The comments on a video.

use std::collections::HashSet;
use std::sync::Arc;

use curiosa_core::types::{Comment, CommentPage, Error, Features};
use curiosa_core::{CallError, Comments, Core};
use iced::widget::{column, container, row, text};
use iced::{Fill, Task, padding, task};

use crate::{Element, Message, look, words};

/// The comments that were loaded so far.
#[derive(Default)]
pub struct Discussion {
    comments: Comments,
    /// The comments with visible replies, by ID.
    open: HashSet<String>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Waiting,
    /// Loading stops when this is dropped.
    Loading(#[allow(dead_code, reason = "it is only dropped")] task::Handle),
    Failed(Arc<CallError>),
}

impl Discussion {
    /// Loads the next page, if there is one.
    pub fn more(&mut self, id: u64, site: &str, video: &str, core: &Core) -> Task<Message> {
        let offered =
            core.site(site).is_some_and(|site| site.info().features.contains(Features::COMMENTS));
        let Some(cursor) = self.comments.next().filter(|_| offered) else { return Task::none() };
        if matches!(self.state, State::Loading(_)) {
            return Task::none();
        }
        let page = core.comments(site, video.to_owned(), cursor);
        let task =
            Task::perform(page, move |result| Message::Comments(id, result.map_err(Arc::new)));
        let (task, handle) = task.abortable();
        self.state = State::Loading(handle.abort_on_drop());
        task
    }

    /// Whether nothing was loaded yet.
    pub fn is_new(&self) -> bool {
        self.comments.next() == Some(None) && matches!(self.state, State::Waiting)
    }

    /// Takes the result of [`Self::more`].
    pub fn loaded(&mut self, result: Result<CommentPage, Arc<CallError>>) {
        self.state = State::Waiting;
        match result {
            Ok(page) => {
                log::info!("{} comments", page.items.len());
                self.comments.add(page);
            }
            Err(error) => {
                log::info!("no comments: {}", words::error("the site", &error));
                self.state = State::Failed(error);
            }
        }
    }

    /// Shows or hides the replies to a comment.
    pub fn toggle(&mut self, comment: String) {
        if !self.open.remove(&comment) {
            self.open.insert(comment);
        }
    }

    /// `site` is its name.
    pub fn view<'a>(&'a self, site: &'a str) -> Element<'a> {
        let now = words::now();
        let threads = self.comments.threads().iter().map(|thread| {
            let id = &thread.comment.id;
            let open = self.open.contains(id);
            let toggle = (!thread.replies.is_empty()).then(|| {
                let words = match (open, thread.replies.len()) {
                    (false, 1) => "Show 1 reply".into(),
                    (false, count) => format!("Show {count} replies"),
                    (true, 1) => "Hide the reply".into(),
                    (true, _) => "Hide the replies".into(),
                };
                let press = crate::watch::Message::Replies(id.clone());
                iced::widget::button(text(words).font(look::MEDIUM))
                    .padding(padding::vertical(4))
                    .style(look::link)
                    .on_press(Message::Watch(press))
            });
            let replies = thread.replies.iter().filter(|_| open);
            let replies = replies
                .map(|reply| container(comment(reply, now)).padding(padding::left(28)).into());
            let first = column![comment(&thread.comment, now), toggle];
            column![first].extend(replies).spacing(12).into()
        });
        let threads = column(threads).spacing(12);
        let first = self.comments.threads().is_empty();
        let button = |words| look::filled(words, look::MEDIUM).style(look::secondary);
        let more = Message::Watch(crate::watch::Message::MoreComments);
        let footer: Option<Element<'_>> = match (&self.state, self.comments.next()) {
            (State::Loading(_), _) => Some(text("Loading comments…").style(text::secondary).into()),
            (State::Failed(error), _) => match **error {
                CallError::Site(Error::Unsupported | Error::NotFound) => Some(
                    text(format!("{site} has no comments on this.")).style(text::secondary).into(),
                ),
                _ => {
                    let retry = button("Try again").on_press(more);
                    Some(column![text(words::error(site, error)), retry].spacing(10).into())
                }
            },
            (State::Waiting, Some(Some(_))) => {
                Some(button("Show more comments").on_press(more).into())
            }
            (State::Waiting, None) if first => {
                Some(text("Nobody wrote anything yet.").style(text::secondary).into())
            }
            (State::Waiting, _) => None,
        };
        let title = text("Comments").size(20).font(look::BOLD).line_height(1.1);
        column![title, (!first).then_some(threads), footer].spacing(12).width(Fill).into()
    }
}

fn comment(comment: &Comment, now: u64) -> Element<'_> {
    let posted = comment.posted.map(|posted| words::ago(posted, now));
    let likes = comment.likes.filter(|likes| *likes != 0).map(|likes| match likes {
        1 => "1 like".into(),
        likes => format!("{likes} likes"),
    });
    let facts = posted.into_iter().chain(likes).collect::<Vec<_>>().join(", ");
    let head = row![text(&comment.author).font(look::BOLD), text(facts).style(text::secondary)];
    column![head.spacing(5).wrap(), text(&comment.text)].into()
}
