//! The sites with their plugins, and where those come from, which is a part of the settings.

use curiosa_core::{
    Answer, Core, InstalledPlugin, OfferedPlugin, PluginRepo, PreparedPlugin, RepoError, l10n,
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
    busy: Option<(Place, String)>,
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
                self.start(place.clone(), l10n().plugin_loads());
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
                self.start(place.clone(), l10n().plugin_installs());
                let told = l10n().plugin_installed();
                let places = (Place::Site(id), place);
                finish(core.install_plugin(*plugin), name, places, told, true)
            }
            Message::Update(id, version) => {
                let place = self.start(Place::Site(id.clone()), l10n().plugin_updates());
                let update = core.update_plugin(&id, version);
                finish(
                    update,
                    self.name(&id),
                    (place.clone(), place),
                    l10n().plugin_updated(),
                    false,
                )
            }
            Message::GoBack(id) => {
                let place = self.start(Place::Site(id.clone()), l10n().plugin_goes_back());
                let back = core.go_back(&id);
                finish(back, self.name(&id), (place.clone(), place), String::new(), false)
            }
            Message::Remove(id) => {
                self.told = None;
                self.ask(Place::Site(id), Question::Remove)
            }
            Message::ReallyRemove(id) => {
                let place = self.start(Place::Site(id.clone()), l10n().plugin_removes());
                let remove = core.remove_plugin(&id);
                finish(
                    remove,
                    self.name(&id),
                    (Place::Offers, place),
                    l10n().plugin_removed(),
                    true,
                )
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
                let place = self.start(Place::Add, l10n().repo_loads());
                let name = words::bare(self.address.trim()).to_owned();
                let told = l10n().repo_added();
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
                            Ok(l10n().repo_removed())
                        }
                        Err(error) => Err(l10n().not_saved(error.to_string())),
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
    fn start(&mut self, place: Place, words: String) -> Place {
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
            let words = l10n().file_fails(file.display().to_string(), error.to_string());
            look::notice(&words, None)
        });
        let sites =
            section(look::heading(l10n().your_sites(), 22.0), sites.chain(failed).collect());

        let mut offers: Vec<_> = offered.iter().map(|offer| self.offer(width, offer)).collect();
        if offers.is_empty() {
            let words = if repos.is_empty() { l10n().no_repos() } else { l10n().no_other_sites() };
            offers.push(text(words).style(text::secondary).into());
        }
        offers.extend(self.told(&Place::Offers));
        let add = section(look::heading(l10n().add_site(), 22.0), offers);

        let check = (!repos.is_empty()).then(|| {
            let words = if *checking { l10n().checking() } else { l10n().check_now() };
            let free = self.busy.is_none() && !checking;
            reach::button(look::words_button(words), free.then(|| message(Message::Check)))
        });
        let title = look::heading(l10n().plugins_from(), 22.0).width(Fill);
        // The button is higher than the words.
        let title = row![title, check].align_y(Center).height(28);
        let repos = repos.iter().map(|repo| self.repo(width, core, repo)).collect();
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
            buttons.push(self.main_button(l10n().update(), Message::Update(id(), update.version)));
        }
        let open = settings::open(Some(id()));
        buttons.push(reach::button(look::words_button(l10n().settings()), Some(open)));
        if site.works {
            let switch = id();
            buttons.push(settings::switch(on, true, move |on| {
                crate::Message::Settings(settings::Message::Site(switch.clone(), on))
            }));
        }
        let state = self.state(&place, text(words::about_site(core, &self.now, site, on)).into());
        let below = [self.update_of(site), self.told(&place)];
        entry(width, &site.name, Some(site.version), state, buttons, below)
    }

    /// What there is to say about an update, if there is anything.
    fn update_of<'a>(&'a self, site: &'a InstalledPlugin) -> Option<Element<'a>> {
        let waiting =
            site.waiting.as_ref().map(|update| text(words::waiting_update(update)).into());
        let problem = site.problem.as_ref().map(|problem| {
            let first = text(l10n().no_update()).font(look::BOLD).style(text::warning);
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
            buttons.push(self.main_button(l10n().update(), Message::Update(id(), update.version)));
        }
        if let Some(earlier) = site.earlier {
            buttons.push(self.button(l10n().go_back_to(earlier), Message::GoBack(id())));
        }
        if site.can_remove {
            buttons.push(self.button(l10n().remove(), Message::Remove(id())));
        }
        let connects = words::plugin_connects(core, &site.id);
        let connects = connects.map(|words| text(words).style(text::secondary).into());
        let state = self.state(&place, text(words::plugin_source(&site.source)).into());
        let below =
            [connects, self.update_of(site), self.told(&place), self.question(&place, &site.name)];
        let version = entry(width, l10n().version(), Some(site.version), state, buttons, below);
        Some(section(look::heading(l10n().plugin(), 22.0), vec![version]))
    }

    fn offer<'a>(&'a self, width: f32, offer: &'a OfferedPlugin) -> Element<'a> {
        let place = Place::Offer(offer.repo.clone(), offer.id.clone());
        let (state, can_install) = words::about_offer(offer);
        let mut buttons = Vec::new();
        if can_install {
            let look = Message::Look(offer.repo.clone(), offer.id.clone());
            buttons.push(self.main_button(l10n().install(), look));
        }
        let below = [self.told(&place), self.question(&place, &offer.name)];
        let state = self.state(&place, text(state).into());
        entry(width, &offer.name, offer.version, state, buttons, below)
    }

    fn repo<'a>(&'a self, width: f32, core: &Core, repo: &'a PluginRepo) -> Element<'a> {
        let state = text(words::about_repo(core, repo)).into();
        let problem = repo.problem.as_ref();
        let problem = problem.map(|problem| warning(problem));
        let remove = self.button(l10n().remove(), Message::RemoveRepo(repo.address.clone()));
        entry(width, words::repo_name(repo), None, state, vec![remove], [problem])
    }

    fn add_repo(&self) -> Element<'_> {
        let field = text_input(&l10n().repo_address(), &self.address)
            .id(ADDRESS)
            .on_input(|words| message(Message::Address(words)))
            .on_submit(message(Message::AddRepo))
            .size(17)
            .padding([0, 16])
            .style(look::field);
        let field = container(field).center_y(look::HEIGHT).width(Fill).style(look::panel);
        let ready = self.busy.is_none() && !self.address.trim().is_empty();
        let add = look::filled(l10n().add(), look::BOLD).style(look::secondary);
        let add = reach::button(add, ready.then_some(message(Message::AddRepo)));
        let waits = self.busy.as_ref().filter(|(place, _)| *place == Place::Add);
        let state = waits.map_or_else(|| l10n().repo_warning(), |(_, words)| words.clone());
        let told = self.told(&Place::Add).unwrap_or_else(|| text(state).into());
        column![row![field, add].spacing(8), told].spacing(8).into()
    }

    /// What it does now, or else this.
    fn state<'a>(&'a self, place: &Place, state: Element<'a>) -> Element<'a> {
        match &self.busy {
            Some((busy, words)) if busy == place => text(words).into(),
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
                (words::before_install(plugin), l10n().install(), Message::Install(plugin.clone()))
            }
            Question::Remove => {
                let Place::Site(id) = place else { return None };
                let words = vec![l10n().remove_question(name), l10n().remove_question_details()];
                (words, l10n().remove(), Message::ReallyRemove(id.clone()))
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
            reach::button(look::words_button(l10n().cancel()), Some(message(Message::Cancel))),
        ];
        let question = column![words, buttons.spacing(18)].spacing(10);
        Some(container(question).id(QUESTION).padding(padding::top(8)).into())
    }

    /// A button that is only words. It rests while something else goes on.
    fn button<'a>(&self, words: impl text::IntoFragment<'a>, press: Message) -> Element<'a> {
        let free = self.busy.is_none();
        reach::button(look::words_button(words), free.then(|| message(press)))
    }

    fn main_button<'a>(&self, words: String, press: Message) -> Element<'a> {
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
    told: String,
    changed: bool,
) -> Task<crate::Message> {
    Task::perform(work, move |result| {
        message(match result {
            Ok(()) => Message::Done(good.clone(), Ok(told.clone()), changed),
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
    name: impl text::IntoFragment<'a>,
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
