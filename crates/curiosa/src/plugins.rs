//! The sites with their plugins, and where those come from, which is a part of the settings.

use curiosa_core::Core;
use iced::widget::{column, container, row, text, text_input};
use iced::{Center, Fill, Task, Theme, padding};

use crate::{Element, look, reach, settings, words};

/// The field for the address of a repo.
const ADDRESS: &str = "address of a repo";
const QUESTION: &str = "question about a plugin";
/// Narrower pages have the buttons below the words.
const BESIDE: f32 = 620.0;

// ---- made up until the core has it ----

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub sites: Vec<Installed>,
    pub offers: Vec<Offer>,
    pub repos: Vec<Repo>,
}

#[derive(Debug, Clone)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub source: Source,
    pub previous: Option<u32>,
    pub update: Option<Update>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Came with the app.
    App,
    /// From the repo with this address, if it is still there.
    Repo(Option<String>),
    /// The person's own file.
    File,
}

#[derive(Debug, Clone)]
pub enum Update {
    Waiting { version: u32, hosts: Vec<String> },
    Refused { version: u32, why: Refusal },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    OtherKey,
    BadSignature,
    OtherContent,
    DoesNotLoad,
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub repo: String,
    pub id: String,
    pub name: String,
    pub version: Option<u32>,
    /// The site here that has the same ID with another key.
    pub taken: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Repo {
    pub address: String,
    pub name: String,
    pub ours: bool,
    pub checked: Option<u64>,
    pub problem: Option<String>,
    pub plugins: usize,
}

#[derive(Debug, Clone)]
pub struct Checked {
    pub repo: String,
    pub id: String,
    pub name: String,
    pub version: u32,
    pub site_hosts: Vec<String>,
    pub media_hosts: Vec<String>,
    pub key: String,
}

// ---- until here ----

/// Something that failed, as words.
type Told<T> = Result<T, String>;

#[derive(Debug, Clone)]
pub enum Message {
    /// Downloads and checks a plugin of a repo, to ask whether to install it. The repo and the ID.
    Look(String, String),
    Looked(Place, Told<Box<Checked>>),
    Install(Box<Checked>),
    GoBack(String),
    /// Asks first.
    Remove(String),
    ReallyRemove(String),
    Cancel,
    /// Shows or hides what a refused update means.
    Explain(String),
    Address(String),
    AddRepo,
    RemoveRepo(String),
    /// Checks one repo for updates.
    Check(String),
    /// What came of something, and whether the sites changed.
    Done(Place, Told<String>, bool),
}

/// Where something is told, which is next to the button that did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A site that is here, by its ID.
    Site(String),
    /// A plugin of a repo, by the repo's address and its own ID.
    Offer(String, String),
    /// A repo, by its address.
    Repo(String),
    /// Below the field for an address.
    Add,
}

#[derive(Debug)]
enum Question {
    Install(Box<Checked>),
    Remove,
}

/// This is not part of a page, because installing goes on when someone leaves the settings.
#[derive(Default)]
pub struct Plugins {
    pub now: Snapshot,
    address: String,
    /// What it waits for, and the words for that. One thing at a time.
    busy: Option<(Place, &'static str)>,
    question: Option<(Place, Question)>,
    /// What came of the last thing.
    told: Option<(Place, Told<String>)>,
    /// The site whose refused update is explained.
    explained: Option<String>,
}

impl Plugins {
    /// Also says whether the sites changed.
    pub fn update(&mut self, message: Message, core: &Core) -> (Task<crate::Message>, bool) {
        let _ = core;
        match message {
            Message::Look(repo, id) => {
                let installed = self.now.sites.iter().any(|site| site.id == id);
                let place = if installed { Place::Site(id) } else { Place::Offer(repo, id) };
                let checked = Checked {
                    repo: "https://git.example.org/velour/plugins".into(),
                    id: "x".into(),
                    name: "Velour".into(),
                    version: 9,
                    site_hosts: vec!["velour.example".into(), "api.velour.example".into()],
                    media_hosts: vec!["cdn.velour.example".into()],
                    key: "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3".into(),
                }; // TEMP
                self.start(place.clone(), "Downloading and checking it…");
                return (
                    Task::done(crate::Message::Plugins(Message::Looked(
                        place,
                        Ok(Box::new(checked)),
                    ))),
                    false,
                ); // TEMP
            }
            Message::Looked(place, result) => {
                self.busy = None;
                match result {
                    Ok(checked) => return (self.ask(place, Question::Install(checked)), false),
                    Err(why) => self.told = Some((place, Err(why))),
                }
            }
            Message::Install(checked) => {
                if let Some((place, _)) = self.question.take() {
                    self.start(place, "Installing…");
                }
                let _ = checked;
            }
            Message::GoBack(id) => self.start(Place::Site(id), "Going back…"),
            Message::Remove(id) => {
                self.told = None;
                return (self.ask(Place::Site(id), Question::Remove), false);
            }
            Message::ReallyRemove(id) => {
                self.question = None;
                self.start(Place::Site(id), "Removing…");
            }
            Message::Cancel => self.question = None,
            Message::Explain(id) => {
                self.explained = if self.explained.as_ref() == Some(&id) { None } else { Some(id) };
            }
            Message::Address(address) => {
                self.address = address;
                self.told.take_if(|(place, _)| *place == Place::Add);
            }
            Message::AddRepo if self.busy.is_none() && !self.address.trim().is_empty() => {
                self.start(Place::Add, "Reading the repository…");
            }
            Message::AddRepo => {}
            Message::RemoveRepo(address) => self.start(Place::Repo(address), "Removing…"),
            Message::Check(address) => {
                self.start(Place::Repo(address), "Looking for updates…");
            }
            Message::Done(place, result, changed) => {
                self.busy = None;
                if place == Place::Add && result.is_ok() {
                    self.address.clear();
                }
                self.told = Some((place, result));
                return (Task::none(), changed);
            }
        }
        (Task::none(), false)
    }

    fn start(&mut self, place: Place, words: &'static str) {
        self.busy = Some((place, words));
        self.question = None;
        self.told = None;
    }

    fn ask(&mut self, place: Place, question: Question) -> Task<crate::Message> {
        self.question = Some((place, question));
        reach::reveal(Some(QUESTION))
    }

    /// Closes the question that is open, and says whether there was one.
    pub fn cancel(&mut self) -> bool {
        self.question.take().is_some()
    }

    pub fn view<'a>(&'a self, width: f32, core: &'a Core) -> Element<'a> {
        let off = core.library().settings().sites_off;
        let Snapshot { sites, offers, repos } = &self.now;
        let sites = sites.iter().map(|site| self.site(width, site, !off.contains(&site.id)));
        let failed = core.failed().iter().map(|(file, error)| {
            look::notice(&format!("{} doesn't work. {error}", file.display()), None)
        });
        let sites = section("Your sites", sites.chain(failed).collect());

        let add = offers.iter().map(|offer| self.offer(width, offer)).collect::<Vec<_>>();
        let add = if add.is_empty() {
            let words = if repos.is_empty() {
                "Add a repository below to find plugins for more sites."
            } else {
                "You have every site that these repositories offer."
            };
            let words = text(words).style(text::secondary);
            column![look::heading("Add a site", 22.0), words].spacing(12).into()
        } else {
            section("Add a site", add)
        };

        let repos = repos.iter().map(|repo| self.repo(width, repo)).collect();
        let from = column![section("Where plugins come from", repos), self.add_repo()].spacing(10);
        column![sites, add, from].spacing(28).into()
    }

    fn site<'a>(&'a self, width: f32, site: &'a Installed, on: bool) -> Element<'a> {
        let place = Place::Site(site.id.clone());
        let id = || site.id.clone();
        let mut buttons = Vec::new();
        let mut explanation = None;
        let state = match &site.update {
            Some(Update::Waiting { version, hosts }) => {
                if let Source::Repo(Some(repo)) = &site.source {
                    let look = Message::Look(repo.clone(), id());
                    buttons.push(self.main_button("Update", look));
                }
                let hosts = list(hosts);
                text(format!("Version {version} also wants to connect to {hosts}")).into()
            }
            Some(Update::Refused { version, why }) => {
                let (short, long) = refusal(*why);
                let open = self.explained.as_ref() == Some(&site.id);
                explanation = open.then(|| text(long).into());
                let words = if open { "Hide this" } else { "What does that mean?" };
                buttons.push(self.button(words, Message::Explain(id())));
                let refused = text(format!("Version {version} was refused."))
                    .font(look::BOLD)
                    .style(text::warning);
                row![refused, text(short)].spacing(4).wrap().into()
            }
            None => text(state(&site.source, on)).into(),
        };
        if let Some(previous) = site.previous {
            let words = format!("Go back to {previous}");
            buttons.push(self.button(words, Message::GoBack(id())));
        }
        if matches!(site.source, Source::Repo(_)) {
            buttons.push(self.button("Remove", Message::Remove(id())));
        }
        let switch = id();
        buttons.push(settings::switch(on, true, move |on| {
            settings::Message::Site(switch.clone(), on)
        }));
        let below = [explanation, self.told(&place), self.question(&place, &site.name)];
        entry(width, &site.name, Some(site.version), self.state(&place, state), buttons, below)
    }

    fn offer<'a>(&'a self, width: f32, offer: &'a Offer) -> Element<'a> {
        let place = Place::Offer(offer.repo.clone(), offer.id.clone());
        let from = bare(&offer.repo);
        let (state, install) = match (&offer.taken, offer.version) {
            (Some(taken), _) => {
                let site = self.now.sites.iter().find(|site| site.name == *taken);
                let removable = site.is_some_and(|site| matches!(site.source, Source::Repo(_)));
                let help = if removable {
                    format!(". Remove {taken} first if you want this one")
                } else {
                    String::new()
                };
                let why = format!("It can't replace {taken}, because someone else made it");
                (format!("From {from}. {why}{help}"), false)
            }
            (None, None) => (format!("From {from}. It needs another version of Curiosa"), false),
            (None, Some(_)) => (format!("From {from}"), true),
        };
        let look = Message::Look(offer.repo.clone(), offer.id.clone());
        let buttons = install.then(|| self.main_button("Install", look)).into_iter().collect();
        let below = [None, self.told(&place), self.question(&place, &offer.name)];
        let state = self.state(&place, text(state).into());
        entry(width, &offer.name, offer.version, state, buttons, below)
    }

    fn repo<'a>(&'a self, width: f32, repo: &'a Repo) -> Element<'a> {
        let place = Place::Repo(repo.address.clone());
        let checked = match repo.checked {
            Some(time) => format!("Checked {}", words::ago(time, words::now())),
            None => "Not checked yet".into(),
        };
        let plugins = match repo.plugins {
            1 => "1 plugin".into(),
            number => format!("{number} plugins"),
        };
        let from = if repo.ours { "From the makers of Curiosa" } else { "Added by you" };
        let state = text(format!("{from}. {plugins}. {checked}")).into();
        let problem = repo.problem.as_ref().filter(|_| self.told(&place).is_none());
        let problem = problem.map(|problem| text(problem).style(text::warning).into());
        let address = || repo.address.clone();
        let buttons = vec![
            self.button("Check now", Message::Check(address())),
            self.button("Remove", Message::RemoveRepo(address())),
        ];
        let name = if repo.ours { &repo.name } else { bare(&repo.address) };
        let below = [problem, self.told(&place), None];
        entry(width, name, None, self.state(&place, state), buttons, below)
    }

    fn add_repo(&self) -> Element<'_> {
        let field = text_input("Address of a Git repository", &self.address)
            .id(ADDRESS)
            .on_input(|words| message(Message::Address(words)))
            .on_submit(message(Message::AddRepo))
            .size(17)
            .padding([0, 16])
            .style(look::field);
        let field = container(field).center_y(look::HEIGHT).width(Fill).style(look::panel);
        let ready = self.busy.is_none() && !self.address.trim().is_empty();
        let add = look::filled("Add", look::BOLD).style(look::secondary);
        let add = reach::button(add, ready.then_some(message(Message::AddRepo)));
        let waits = self.busy.as_ref().filter(|(place, _)| *place == Place::Add);
        let state = waits.map_or(
            "Only add addresses of people you trust. A plugin decides what Curiosa shows of its site.",
            |(_, words)| words,
        );
        let told = self.told(&Place::Add).unwrap_or_else(|| text(state).into());
        column![row![field, add].spacing(8), told].spacing(8).into()
    }

    /// What it does now, or else this.
    fn state<'a>(&'a self, place: &Place, state: Element<'a>) -> Element<'a> {
        match &self.busy {
            Some((busy, words)) if busy == place => text(*words).into(),
            _ => state,
        }
    }

    fn told<'a>(&'a self, place: &Place) -> Option<Element<'a>> {
        let (_, told) = self.told.as_ref().filter(|(about, _)| about == place)?;
        Some(match told {
            Ok(words) => text(words).into(),
            Err(words) => text(words).style(text::warning).into(),
        })
    }

    fn question<'a>(&'a self, place: &Place, name: &'a str) -> Option<Element<'a>> {
        let (_, question) = self.question.as_ref().filter(|(about, _)| about == place)?;
        let (words, yes, press) = match question {
            Question::Install(checked) => {
                let update = matches!(place, Place::Site(_));
                let words = if update { updating(checked) } else { installing(checked) };
                let yes = if update { "Update" } else { "Install" };
                (words, yes, Message::Install(checked.clone()))
            }
            Question::Remove => {
                let Place::Site(id) = place else { return None };
                let words = vec![
                    format!("Remove {name}?"),
                    "That also logs you out of the site. Your history, subscriptions and playlists \
                     stay."
                        .into(),
                ];
                (words, "Remove", Message::ReallyRemove(id.clone()))
            }
        };
        let mut words = words.into_iter();
        let first = words.next().map(|words| text(words).font(look::BOLD));
        let words = column![first]
            .extend(words.map(|words| {
                // Keys are longer than a narrow page.
                text(words).wrapping(text::Wrapping::WordOrGlyph).into()
            }))
            .spacing(6);
        let yes = look::filled(yes, look::BOLD).style(look::primary);
        let buttons = row![
            reach::button(yes, Some(message(press))),
            reach::button(look::words_button("Cancel"), Some(message(Message::Cancel))),
        ];
        let question = column![words, buttons.spacing(18)].spacing(10);
        Some(container(question).id(QUESTION).padding(padding::top(8)).into())
    }

    /// A button that is only words. It rests while something else goes on.
    fn button<'a>(&self, words: impl text::IntoFragment<'a>, press: Message) -> Element<'a> {
        let rests = self.busy.is_some() && !matches!(press, Message::Explain(_));
        reach::button(look::words_button(words), (!rests).then(|| message(press)))
    }

    fn main_button<'a>(&self, words: &'a str, press: Message) -> Element<'a> {
        let button = look::filled(words, look::BOLD).style(look::primary);
        reach::button(button, self.busy.is_none().then(|| message(press)))
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Plugins(message)
}

fn section<'a>(title: &'a str, entries: Vec<Element<'a>>) -> Element<'a> {
    column![look::heading(title, 22.0), column(entries).spacing(6)].spacing(12).into()
}

/// One site or repo, with what can be done with it.
fn entry<'a>(
    width: f32,
    name: &'a str,
    version: Option<u32>,
    state: Element<'a>,
    buttons: Vec<Element<'a>>,
    below: [Option<Element<'a>>; 3],
) -> Element<'a> {
    let version = version.map(|version| text(version).size(14).style(text::secondary));
    let title = row![look::heading(name, 19.0), version].spacing(5).align_y(iced::Bottom).wrap();
    let about = column![title, state].spacing(3).width(Fill);
    let buttons = (!buttons.is_empty()).then(|| row(buttons).spacing(18).align_y(Center));
    let content: Element<'a> = if width < BESIDE {
        column![about, buttons.map(Row::wrap)].spacing(4).into()
    } else {
        row![about, buttons].spacing(20).align_y(Center).into()
    };
    let below = below.into_iter().flatten();
    let content = column![content].extend(below).spacing(6);
    container(content).padding([10, 18]).width(Fill).style(look::panel).into()
}

type Row<'a> = iced::widget::Row<'a, crate::Message, Theme, curiosa_video::Renderer>;

/// An address as people say it.
fn bare(address: &str) -> &str {
    address.strip_prefix("https://").unwrap_or(address).trim_end_matches('/')
}

fn state(source: &Source, on: bool) -> &'static str {
    match (source, on) {
        (_, false) => "Turned off",
        (Source::App | Source::Repo(Some(_)), true) => "Is searched and shown",
        (Source::Repo(None), true) => {
            "Is searched and shown, but gets no updates, because its repository was removed"
        }
        (Source::File, true) => "Is searched and shown. This is your own file, without updates",
    }
}

/// Why an update was refused, and what that means.
fn refusal(why: Refusal) -> (&'static str, &'static str) {
    match why {
        Refusal::OtherKey => (
            "It's signed with a different key than the version you have",
            "Either the author lost their key and made a new one, or someone else wants to send you \
             their plugin. Ask the author. If the new key is theirs, remove the plugin and install \
             it again. The version you have keeps working.",
        ),
        Refusal::BadSignature => (
            "The file isn't the one that the author signed",
            "It was damaged or changed after the author signed it. Curiosa looks again tomorrow. The \
             version you have keeps working.",
        ),
        Refusal::OtherContent => (
            "The file isn't what its repository says it is",
            "The author probably made a mistake when they published it. You can tell them. The \
             version you have keeps working.",
        ),
        Refusal::DoesNotLoad => (
            "It doesn't work in this version of Curiosa",
            "The author made a mistake, or you need a newer Curiosa. The version you have keeps \
             working.",
        ),
    }
}

/// What someone should know before a plugin of someone else gets in.
fn installing(plugin: &Checked) -> Vec<String> {
    vec![
        format!("Install {} from {}?", plugin.name, bare(&plugin.repo)),
        connections(plugin),
        format!(
            "Its author's key is {}. From now on, only updates with this key are installed.",
            plugin.key
        ),
    ]
}

fn updating(plugin: &Checked) -> Vec<String> {
    vec![format!("Update {} to version {}?", plugin.name, plugin.version), connections(plugin)]
}

fn connections(plugin: &Checked) -> String {
    let mut words = format!(
        "It may connect to {}, which also get your login if you log in.",
        list(&plugin.site_hosts)
    );
    if !plugin.media_hosts.is_empty() {
        words += &format!(" Pictures and videos come from {}.", list(&plugin.media_hosts));
    }
    words
}

/// `a, b and c`.
fn list(words: &[String]) -> String {
    match words {
        [] => "nothing".into(),
        [one] => one.clone(),
        [start @ .., last] => format!("{} and {last}", start.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let words = ["a", "b", "c"].map(String::from);
        assert_eq!(list(&words[..1]), "a");
        assert_eq!(list(&words[..2]), "a and b");
        assert_eq!(list(&words), "a, b and c");
    }

    #[test]
    fn addresses() {
        assert_eq!(bare("https://git.example.org/a/b/"), "git.example.org/a/b");
    }
}
