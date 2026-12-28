//! The choices below a search: sorting, length, and so on.

use std::fmt;

use curiosa_core::search::{ages, all_sites, heights, lengths, sorts};
use curiosa_core::types::Sort;
use curiosa_core::{Criterion, Search, l10n};
use iced::widget::{button, column, container, pick_list, row, text};
use iced::{Center, Fill, padding};

use crate::card::Names;
use crate::{Element, Message, list, look, words};

const SPACING: f32 = 4.0;

/// Something to choose, with its words.
#[derive(Debug, Clone, PartialEq)]
struct Choice<T> {
    value: T,
    words: String,
}

impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

fn choices<T, const N: usize>(choices: [(T, String); N]) -> Vec<Choice<T>> {
    choices.map(|(value, words)| Choice { value, words }).into()
}

/// Whether there is anything to clear.
pub fn active(search: &Search, site: Option<&String>) -> bool {
    *search != Search::new(&*search.words) || site.is_some()
}

/// `site` is the only one to search, if someone chose one. `missing` is what each site can't do.
pub fn view<'a>(
    search: &'a Search,
    site: Option<&'a String>,
    names: &'a Names,
    missing: &[(&'a str, Vec<Criterion>)],
    width: f32,
) -> Element<'a> {
    let only = site.cloned();
    let filter = move |search| Message::Filter(search, only.clone());

    let sort = field(l10n().sort_by(), choices(sorts()), search.sort.unwrap_or(Sort::Relevance), {
        let filter = filter.clone();
        move |sort| {
            let sort = Some(sort).filter(|sort| *sort != Sort::Relevance);
            filter(Search { sort, ..search.clone() })
        }
    });
    let length = field(
        l10n().filter_length(),
        choices(lengths()),
        (search.min_duration, search.max_duration),
        {
            let filter = filter.clone();
            move |(min_duration, max_duration)| {
                filter(Search { min_duration, max_duration, ..search.clone() })
            }
        },
    );
    let uploaded = field(l10n().filter_uploaded(), choices(ages()), search.uploaded_within, {
        let filter = filter.clone();
        move |uploaded_within| filter(Search { uploaded_within, ..search.clone() })
    });
    let quality = field(l10n().quality(), choices(heights()), search.min_height, {
        move |min_height| filter(Search { min_height, ..search.clone() })
    });
    let mut sites: Vec<_> = names
        .iter()
        .map(|(id, name)| Choice { value: Some(id.clone()), words: name.clone() })
        .collect();
    sites.sort_by(|a, b| a.words.cmp(&b.words));
    let all = all_sites(sites.len());
    sites.insert(0, Choice { value: None, words: all });
    let sites =
        field(l10n().sites(), sites, site.cloned(), |site| Message::Filter(search.clone(), site));

    let columns = if width >= 720.0 { 5.0 } else { 3.0 };
    let one = ((width - (columns - 1.0) * SPACING) / columns).floor();
    let fields = [sort, length, uploaded, quality, sites];
    let fields = fields.map(|field| container(field).width(one).into());
    let fields = row(fields).spacing(SPACING).wrap().vertical_spacing(SPACING);

    let mut notes = missing
        .iter()
        .filter_map(|(site, criteria)| words::missing(list::name(names, site), criteria))
        .map(|words| text(words).font(look::BOLD).into())
        .peekable();
    let any = notes.peek().is_some();
    let notes = column(notes).width(Fill);
    let clear = active(search, site).then(|| {
        let clear = Message::Filter(Search::new(&*search.words), None);
        let bar = row![notes, link(l10n().clear_filters(), clear)].spacing(18).align_y(Center);
        // Without a note, the button stands alone.
        let style = if any { look::panel } else { container::transparent };
        container(bar).padding(if any { [4, 16] } else { [0, 0] }).style(style)
    });
    column![fields, clear].spacing(10).into()
}

/// Pink words that do something, as high as a button.
pub fn link<'a>(words: String, message: Message) -> look::Button<'a> {
    button(container(text(words).font(look::BOLD)).center_y(Fill))
        .height(look::HEIGHT)
        .padding(0)
        .style(look::link)
        .on_press(message)
}

/// A list to choose from, with a label in it.
fn field<'a, T: Clone + PartialEq + 'a>(
    label: String,
    choices: Vec<Choice<T>>,
    chosen: T,
    message: impl Fn(T) -> Message + 'a,
) -> Element<'a> {
    let chosen = choices.iter().find(|choice| choice.value == chosen).cloned();
    // Iced puts the words of a list in its middle, so the label is outside of it.
    let list = pick_list(choices, chosen, move |choice| message(choice.value))
        .width(Fill)
        .font(look::BOLD)
        .padding(padding::horizontal(14).top(3).bottom(6))
        .style(look::choices)
        .menu_style(look::menu);
    let label = container(text(label).size(14).style(text::secondary).line_height(1.1));
    container(column![label.padding(padding::left(14).top(6)), list]).style(look::panel).into()
}
