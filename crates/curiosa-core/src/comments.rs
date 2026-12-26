use std::collections::HashMap;

use crate::types::{Comment, CommentPage};

/// The comments on a video, with the replies next to what they answer.
#[derive(Clone, Debug, Default)]
pub struct Comments {
    threads: Vec<Thread>,
    /// Which thread a comment is in, by ID.
    known: HashMap<String, usize>,
    pages: usize,
    next: Option<String>,
}

/// A comment with all replies, and the replies to those.
#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    /// What started it.
    pub comment: Comment,
    /// In the order of the site. `parent` says what each one answers.
    pub replies: Vec<Comment>,
}

impl Comments {
    /// Adds the next page.
    pub fn add(&mut self, page: CommentPage) {
        for comment in page.items {
            // New comments push others to the next page, which then has them again.
            if self.known.contains_key(&comment.id) {
                continue;
            }
            let thread = comment.parent.as_ref().and_then(|parent| self.known.get(parent)).copied();
            // Sites have replies after their comment. If it was deleted, the reply stands alone.
            let index = thread.unwrap_or(self.threads.len());
            self.known.insert(comment.id.clone(), index);
            match self.threads.get_mut(index) {
                Some(thread) => thread.replies.push(comment),
                None => self.threads.push(Thread { comment, replies: vec![] }),
            }
        }
        self.pages += 1;
        self.next = page.next;
    }

    /// The comments so far, in the order of the site.
    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    /// The cursor of the next page, or `None` if that was everything. The first page has the cursor
    /// `Some(None)`.
    pub fn next(&self) -> Option<Option<String>> {
        if self.pages == 0 { Some(None) } else { self.next.clone().map(Some) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, parent: Option<&str>) -> Comment {
        Comment {
            id: id.into(),
            parent: parent.map(Into::into),
            author: String::new(),
            text: String::new(),
            posted: None,
            likes: None,
        }
    }

    #[test]
    fn replies_are_with_their_comment() {
        let mut comments = Comments::default();
        assert_eq!(comments.next(), Some(None));
        let items = vec![
            comment("1", None),
            comment("1.1", Some("1")),
            comment("1.1.1", Some("1.1")),
            comment("2", None),
            comment("x", Some("deleted")),
        ];
        comments.add(CommentPage { items, next: Some("b".into()) });
        assert_eq!(comments.next(), Some(Some("b".into())));
        // One again, and a late reply.
        let items = vec![comment("2", None), comment("1.2", Some("1")), comment("3", None)];
        comments.add(CommentPage { items, next: None });
        assert_eq!(comments.next(), None);

        let threads: Vec<_> = comments
            .threads()
            .iter()
            .map(|thread| {
                let replies = thread.replies.iter().map(|reply| reply.id.as_str());
                (thread.comment.id.as_str(), replies.collect::<Vec<_>>())
            })
            .collect();
        let expected =
            [("1", vec!["1.1", "1.1.1", "1.2"]), ("2", vec![]), ("x", vec![]), ("3", vec![])];
        assert_eq!(threads, expected);
    }
}
