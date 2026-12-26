use curiosa_plugin::*;
use scraper::{ElementRef, Html};

use crate::list::{ago, all, count, first, text};

/// The rest of a class that starts with this.
fn class_after(element: ElementRef, prefix: &str) -> Option<String> {
    let id = element.value().classes().find_map(|class| class.strip_prefix(prefix))?;
    // The page also has a template, with a placeholder.
    (!id.is_empty() && !id.contains('[')).then(|| id.into())
}

/// Replies come right after the comment they answer.
pub fn comments(page: &str, now: Timestamp) -> Vec<Comment> {
    let page = Html::parse_document(page);
    let read = |block: ElementRef| {
        let parents = block.ancestors().filter_map(ElementRef::wrap);
        let text = |selector| first(block, selector).and_then(text);
        Some(Comment {
            id: class_after(block, "commentTag")?,
            parent: parents.filter_map(|parent| class_after(parent, "childrenOf")).next(),
            author: text("a.usernameLink").unwrap_or_default(),
            text: text(".commentMessage > span")?,
            posted: text(".date").and_then(|text| ago(&text, now)),
            likes: text(".voteTotal")
                .and_then(|text| count(&text))
                .and_then(|likes| likes.try_into().ok()),
        })
    };
    all(page.root_element(), ".commentBlock").into_iter().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_comments_and_replies() {
        let comments = comments(include_str!("../tests/comments.html"), 1_800_000_000);
        assert_eq!(comments.len(), 2);
        assert_eq!((comments[0].author.as_str(), comments[0].likes), ("Sample User 1", Some(18)));
        assert_eq!(comments[0].text, "Sample comment text.");
        assert_eq!(comments[0].posted, Some(1_800_000_000 - 4 * 30 * 86_400));
        assert_eq!(comments[0].parent, None);
        assert_eq!(comments[1].parent.as_ref(), Some(&comments[0].id));
    }
}
