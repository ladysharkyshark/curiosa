//! The sites with their plugins, and where those come from, which is a part of the settings.

use curiosa_core::types::{Features, SettingKind};
use curiosa_core::{
    Answer, Core, InstalledPlugin, OfferedPlugin, PluginRepo, PluginSource, PreparedPlugin,
    RepoError, WaitingUpdate,
};
use iced::widget::{column, container, row, text, text_input};
use iced::{Center, Fill, Task, Theme, padding};

use crate::{Element, look, reach, settings, watch, words};

/// The field for the address of a repo.
const ADDRESS: &str = "address of a repo";
const QUESTION: &str = "question about a plugin";
/// Narrower pages have the buttons below the words.
const BESIDE: f32 = 620.0;

/// Something that failed, as words.
type Told<T> = Result<T, String>;

#[derive(Debug, Clone)]
pub enum Message {
    /// Downloads and checks a plugin of a repo, to ask whether to install it. The repo and the ID.
    Look(String, String),
    Looked(Place, Told<Box<PreparedPlugin>>),
    Install(Box<PreparedPlugin>),
    /// Agrees to the new hosts of an update, by the ID and version.
    Update(String, u32),
    GoBack(String),
    /// Asks first.
    Remove(String),
    ReallyRemove(String),
    Cancel,
    Address(String),
    AddRepo,
    RemoveRepo(String),
    /// Looks for updates in all repos.
    Check,
    Checked,
    /// What came of something, and whether there are other sites now.
    Done(Place, Told<String>, bool),
}

/// Where something is told, which is next to the button that did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A site that is here, by its ID.
    Site(String),
    /// A plugin of a repo, by the repo's address and its own ID.
    Offer(String, String),
    /// Below the sites that can be added.
    Offers,
    /// Below the field for an address.
    Add,
}

#[derive(Debug)]
enum Question {
    Install(Box<PreparedPlugin>),
    Remove,
}

/// This is not part of a page, because installing goes on when someone leaves the settings.
#[derive(Default)]
pub struct Plugins {
    now: curiosa_core::Plugins,
    address: String,
    /// What it waits for, and the words for that. One thing at a time.
    busy: Option<(Place, &'static str)>,
    question: Option<(Place, Question)>,
    /// What came of the last thing.
    told: Option<(Place, Told<String>)>,
}

impl Plugins {
    pub fn new(core: &Core) -> Self {
        let mut plugins = Self::default();
        plugins.refresh(core);
        plugins
    }

    /// Reads again what is installed and offered.
    pub fn refresh(&mut self, core: &Core) {
        if let Some(now) = watch::log_problem(core.plugins()) {
            self.now = now;
        }
    }

    /// Also says whether there are other sites now, so that the lists have to be loaded again.
    pub fn update(&mut self, message: Message, core: &Core) -> (Task<crate::Message>, bool) {
        let task = match message {
            Message::Look(repo, id) => {
                let name = self.name(&id);
                let place = Place::Offer(repo.clone(), id.clone());
                self.start(place.clone(), "Downloading and checking it…");
                Task::perform(core.prepare_plugin(&repo, &id), move |result| {
                    let result = result.map(Box::new);
                    let result = result.map_err(|error| words::repo_error(&name, &error));
                    self::message(Message::Looked(place.clone(), result))
                })
            }
            Message::Looked(place, result) => {
                self.busy = None;
                match result {
                    Ok(plugin) => self.ask(place, Question::Install(plugin)),
                    Err(why) => {
                        self.told = Some((place, Err(why)));
                        Task::none()
                    }
                }
            }
            Message::Install(plugin) => {
                let (id, name) = (plugin.info().id.clone(), plugin.info().name.clone());
                let place = Place::Offer(plugin.repo().to_owned(), id.clone());
                self.start(place.clone(), "Installing it…");
                let told = "Installed.";
                let places = (Place::Site(id), place);
                finish(core.install_plugin(*plugin), name, places, told, true)
            }
            Message::Update(id, version) => {
                let place = self.start(Place::Site(id.clone()), "Updating it…");
                let update = core.update_plugin(&id, version);
                finish(update, self.name(&id), (place.clone(), place), "Updated.", false)
            }
            Message::GoBack(id) => {
                let place = self.start(Place::Site(id.clone()), "Going back…");
                let back = core.go_back(&id);
                finish(back, self.name(&id), (place.clone(), place), "", false)
            }
            Message::Remove(id) => {
                self.told = None;
                self.ask(Place::Site(id), Question::Remove)
            }
            Message::ReallyRemove(id) => {
                let place = self.start(Place::Site(id.clone()), "Removing it…");
                let remove = core.remove_plugin(&id);
                finish(remove, self.name(&id), (Place::Offers, place), "Removed.", true)
            }
            Message::Cancel => {
                self.question = None;
                Task::none()
            }
            Message::Address(address) => {
                self.address = address;
                self.told.take_if(|(place, _)| *place == Place::Add);
                Task::none()
            }
            Message::AddRepo if self.busy.is_none() && !self.address.trim().is_empty() => {
                let place = self.start(Place::Add, "Reading the repository…");
                let name = bare(self.address.trim()).to_owned();
                let told = "Added. If it has something new, you can install it above.";
                finish(core.add_repo(&self.address), name, (place.clone(), place), told, false)
            }
            Message::AddRepo => Task::none(),
            Message::RemoveRepo(address) => {
                self.question = None;
                self.told = Some((
                    Place::Add,
                    match core.remove_repo(&address) {
                        Ok(()) => {
                            // To undo it.
                            self.address = address;
                            Ok("Removed. Sites that you installed from it stay, but get no updates. \
                                To undo this, add it again."
                                .into())
                        }
                        Err(error) => Err(error.to_string()),
                    },
                ));
                Task::none()
            }
            Message::Check => {
                self.told = None;
                Task::perform(core.check_plugins(), |result| {
                    watch::log_problem(result);
                    self::message(Message::Checked)
                })
            }
            // The repos and sites say what came of it.
            Message::Checked => Task::none(),
            Message::Done(place, result, changed) => {
                self.busy = None;
                self.refresh(core);
                if place == Place::Add && result.is_ok() {
                    self.address.clear();
                }
                let changed = changed && result.is_ok();
                self.told = Some((place, result));
                return (Task::none(), changed);
            }
        };
        (task, false)
    }

    /// Something begins, and everything else rests until it is done.
    fn start(&mut self, place: Place, words: &'static str) -> Place {
        self.busy = Some((place.clone(), words));
        self.question = None;
        self.told = None;
        place
    }

    fn ask(&mut self, place: Place, question: Question) -> Task<crate::Message> {
        self.question = Some((place, question));
        reach::reveal(Some(QUESTION))
    }

    /// Closes the question that is open, and says whether there was one.
    pub fn cancel(&mut self) -> bool {
        self.question.take().is_some()
    }

    /// What a site is called, also if it isn't installed.
    fn name(&self, id: &str) -> String {
        let installed = self.now.installed.iter().map(|plugin| (&plugin.id, &plugin.name));
        let offered = self.now.offered.iter().map(|plugin| (&plugin.id, &plugin.name));
        let name = installed.chain(offered).find(|(other, _)| *other == id);
        name.map_or(id, |(_, name)| name).to_owned()
    }

    pub fn view<'a>(&'a self, width: f32, core: &'a Core) -> Element<'a> {
        let off = core.library().settings().sites_off;
        let curiosa_core::Plugins { installed, offered, repos, checking } = &self.now;
        let sites =
            installed.iter().map(|site| self.site(width, core, site, !off.contains(&site.id)));
        let failed = core.failed().iter().map(|(file, error)| {
            look::notice(&format!("{} doesn't work. {error}", file.display()), None)
        });
        let sites = section(look::heading("Your sites", 22.0), sites.chain(failed).collect());

        let mut offers: Vec<_> = offered.iter().map(|offer| self.offer(width, offer)).collect();
        if offers.is_empty() {
            let words = if repos.is_empty() {
                "Add a repository below to find more sites."
            } else {
                "There are no other sites in the repositories below."
            };
            offers.push(text(words).style(text::secondary).into());
        }
        offers.extend(self.told(&Place::Offers));
        let add = section(look::heading("Add a site", 22.0), offers);

        let check = (!repos.is_empty()).then(|| {
            let words = if *checking { "Checking…" } else { "Check now" };
            let free = self.busy.is_none() && !checking;
            reach::button(look::words_button(words), free.then(|| message(Message::Check)))
        });
        let title = look::heading("Where plugins come from", 22.0).width(Fill);
        // The button is higher than the words.
        let title = row![title, check].align_y(Center).height(28);
        let repos = repos.iter().map(|repo| self.repo(width, repo)).collect();
        let from = column![section(title, repos), self.add_repo()].spacing(10);
        column![sites, add, from].spacing(28).into()
    }

    fn site<'a>(
        &'a self,
        width: f32,
        core: &Core,
        site: &'a InstalledPlugin,
        on: bool,
    ) -> Element<'a> {
        let place = Place::Site(site.id.clone());
        let id = || site.id.clone();
        let mut buttons = Vec::new();
        if let Some(update) = &site.waiting {
            buttons.push(self.main_button("Update", Message::Update(id(), update.version)));
        }
        let open = settings::open(Some(id()));
        buttons.push(reach::button(look::words_button("Settings"), Some(open)));
        if site.works {
            let switch = id();
            buttons.push(settings::switch(on, true, move |on| {
                crate::Message::Settings(settings::Message::Site(switch.clone(), on))
            }));
        }
        let state = self.state(&place, text(self.about(core, site, on)).into());
        let below = [self.update_of(site), self.told(&place)];
        entry(width, &site.name, Some(site.version), state, buttons, below)
    }

    /// What there is to say about an update, if there is anything.
    fn update_of<'a>(&'a self, site: &'a InstalledPlugin) -> Option<Element<'a>> {
        let waiting = site.waiting.as_ref().map(|update| text(waiting(update)).into());
        let problem = site.problem.as_ref().map(|problem| {
            let first = text("No update.").font(look::BOLD).style(text::warning);
            row![first, text(problem)].spacing(4).wrap().into()
        });
        let both: Vec<_> = waiting.into_iter().chain(problem).collect();
        (!both.is_empty()).then(|| column(both).spacing(6).into())
    }

    /// Whether there is a plugin for a site.
    pub fn has(&self, id: &str) -> bool {
        self.now.installed.iter().any(|plugin| plugin.id == id)
    }

    /// The plugin of a site, for the page of that site.
    pub fn plugin<'a>(&'a self, width: f32, core: &Core, id: &str) -> Option<Element<'a>> {
        let site = self.now.installed.iter().find(|plugin| plugin.id == id)?;
        let place = Place::Site(site.id.clone());
        let id = || site.id.clone();
        let mut buttons = Vec::new();
        if let Some(update) = &site.waiting {
            buttons.push(self.main_button("Update", Message::Update(id(), update.version)));
        }
        if let Some(earlier) = site.earlier {
            buttons.push(self.button(format!("Go back to {earlier}"), Message::GoBack(id())));
        }
        if site.can_remove {
            buttons.push(self.button("Remove", Message::Remove(id())));
        }
        let from = match &site.source {
            PluginSource::App => "It came with Curiosa".into(),
            PluginSource::Repo(address) => format!("From {}", bare(address)),
            PluginSource::OwnFile => "Your own file".into(),
        };
        let connects = core.site(&site.id).map(|site| {
            let hosts = site.server().map(bare).into_iter().map(str::to_owned);
            let hosts: Vec<_> = hosts.chain(site.info().site_hosts.iter().cloned()).collect();
            text(format!("It may connect to {}", list(&hosts))).style(text::secondary).into()
        });
        let state = self.state(&place, text(from).into());
        let below =
            [connects, self.update_of(site), self.told(&place), self.question(&place, &site.name)];
        let version = entry(width, "Version", Some(site.version), state, buttons, below);
        Some(section(look::heading("Plugin", 22.0), vec![version]))
    }

    /// What there is to say about a site.
    fn about(&self, core: &Core, site: &InstalledPlugin, on: bool) -> String {
        if !site.works {
            return "Doesn't work with this version of Curiosa, and waits for an update".into();
        }
        let needs_login = |site: std::sync::Arc<dyn curiosa_core::Site>| {
            site.info().features.contains(Features::NEEDS_ACCOUNT)
        };
        let state = if !on {
            "Turned off"
        } else if core.needs_server(&site.id) {
            "Needs the address of your server in its settings"
        } else if core.site(&site.id).is_some_and(needs_login) && !core.is_logged_in(&site.id) {
            "Needs a login in its settings"
        } else {
            "Is searched and shown"
        };
        let more = match (&site.source, site.skipped) {
            (PluginSource::OwnFile, _) => "This is your own file, without updates".into(),
            (PluginSource::Repo(address), _)
                if !self.now.repos.iter().any(|repo| repo.address == *address) =>
            {
                "It gets no updates, because its repository isn't in the list below".into()
            }
            (_, Some(skipped)) => {
                format!("You went back from version {skipped}, so it waits for a newer one")
            }
            _ => return state.into(),
        };
        format!("{state}. {more}")
    }

    fn offer<'a>(&'a self, width: f32, offer: &'a OfferedPlugin) -> Element<'a> {
        let place = Place::Offer(offer.repo.clone(), offer.id.clone());
        let mut state = format!("From {}", bare(&offer.repo));
        let mut buttons = Vec::new();
        if let Some(why) = offer.blocked {
            state += &format!(". {}", words::blocked(&offer.name, why));
        } else if offer.version.is_none() {
            state += ". It is for another version of Curiosa";
        } else {
            let look = Message::Look(offer.repo.clone(), offer.id.clone());
            buttons.push(self.main_button("Install", look));
        }
        let below = [self.told(&place), self.question(&place, &offer.name)];
        let state = self.state(&place, text(state).into());
        entry(width, &offer.name, offer.version, state, buttons, below)
    }

    fn repo<'a>(&'a self, width: f32, repo: &'a PluginRepo) -> Element<'a> {
        let from = if repo.ours { "From the makers of Curiosa" } else { "Added by you" };
        let plugins = match repo.plugins {
            1 => "1 plugin".into(),
            number => format!("{number} plugins"),
        };
        let checked = match repo.checked {
            Some(time) => format!("Checked {}", words::ago(time, words::now())),
            None => "Not checked yet".into(),
        };
        let state = match repo.name {
            Some(_) => format!("{from}. {plugins}. {checked}"),
            // It was never read.
            None => format!("{from}. {checked}"),
        };
        let state = text(state).into();
        let problem = repo.problem.as_ref();
        let problem = problem.map(|problem| warning(problem));
        let remove = self.button("Remove", Message::RemoveRepo(repo.address.clone()));
        let name = if repo.ours { "Curiosa" } else { bare(&repo.address) };
        entry(width, name, None, state, vec![remove], [problem])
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
        let told = self.told.as_ref().filter(|(about, _)| about == place);
        let (_, told) = told.filter(|(_, told)| *told != Ok(String::new()))?;
        Some(match told {
            Ok(words) => text(words).into(),
            Err(words) => warning(words),
        })
    }

    fn question<'a>(&'a self, place: &Place, name: &'a str) -> Option<Element<'a>> {
        let (_, question) = self.question.as_ref().filter(|(about, _)| about == place)?;
        let (words, yes, press) = match question {
            Question::Install(plugin) => {
                (installing(plugin), "Install", Message::Install(plugin.clone()))
            }
            Question::Remove => {
                let Place::Site(id) = place else { return None };
                let words = vec![
                    format!("Remove {name}?"),
                    "That also logs you out of the site and deletes its settings. Your history, subscriptions and playlists \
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
        let free = self.busy.is_none();
        reach::button(look::words_button(words), free.then(|| message(press)))
    }

    fn main_button<'a>(&self, words: &'a str, press: Message) -> Element<'a> {
        let button = look::filled(words, look::BOLD).style(look::primary);
        reach::button(button, self.busy.is_none().then(|| message(press)))
    }
}

fn message(message: Message) -> crate::Message {
    crate::Message::Plugins(message)
}

/// Does something and tells the result, at the first place if it worked and else at the second.
fn finish(
    work: Answer<'static, (), RepoError>,
    name: String,
    (good, bad): (Place, Place),
    told: &'static str,
    changed: bool,
) -> Task<crate::Message> {
    Task::perform(work, move |result| {
        message(match result {
            Ok(()) => Message::Done(good.clone(), Ok(told.into()), changed),
            Err(error) => {
                Message::Done(bad.clone(), Err(words::repo_error(&name, &error)), changed)
            }
        })
    })
}

fn warning(words: &str) -> Element<'_> {
    text(words).style(text::warning).into()
}

fn section<'a>(title: impl Into<Element<'a>>, entries: Vec<Element<'a>>) -> Element<'a> {
    column![title.into(), column(entries).spacing(6)].spacing(12).into()
}

/// One site or repo, with what can be done with it.
fn entry<'a, const N: usize>(
    width: f32,
    name: &'a str,
    version: Option<u32>,
    state: Element<'a>,
    buttons: Vec<Element<'a>>,
    below: [Option<Element<'a>>; N],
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

/// What someone agrees to with an update.
fn waiting(update: &WaitingUpdate) -> String {
    let WaitingUpdate { version, new_site_hosts, new_media_hosts } = update;
    let mut wants = Vec::new();
    if !new_site_hosts.is_empty() {
        wants.push(format!(
            "connect to {}, where your login would be sent too",
            list(new_site_hosts)
        ));
    }
    if !new_media_hosts.is_empty() {
        wants.push(format!("get pictures and videos from {}", list(new_media_hosts)));
    }
    format!("Version {version} is there. It also wants to {}.", wants.join(", and to "))
}

/// What someone should know before a plugin of someone else gets in.
fn installing(plugin: &PreparedPlugin) -> Vec<String> {
    let info = plugin.info();
    let mut connects = info.site_hosts.clone();
    if info.settings.iter().any(|setting| setting.kind == SettingKind::Server) {
        connects.push("the server that you enter in its settings".into());
    }
    let mut hosts = format!(
        "It may connect to {}. If you log in to the site, your login is sent there.",
        list(&connects)
    );
    if !info.media_hosts.is_empty() {
        hosts += &format!(" Pictures and videos come from {}.", list(&info.media_hosts));
    }
    vec![
        format!("Install {} from {}?", info.name, bare(plugin.repo())),
        hosts,
        format!(
            "Its author's key is {}. Only updates with this key will be installed.",
            plugin.key()
        ),
    ]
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
