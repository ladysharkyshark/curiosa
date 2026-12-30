//! Words about plugins and the repos that they come from.

use super::{ago, and, blocked};
use crate::l10n;
use crate::plugins::{
    InstalledPlugin, OfferedPlugin, PluginRepo, PluginSource, PreparedPlugin, WaitingUpdate,
};
use crate::types::{Features, SettingKind};
use crate::{Core, Plugins};

/// An address as people say it.
pub fn bare(address: &str) -> &str {
    address.strip_prefix("https://").unwrap_or(address).trim_end_matches('/')
}

/// What there is to say about a site. `on` is whether someone wants to see it.
pub fn about_site(core: &Core, plugins: &Plugins, plugin: &InstalledPlugin, on: bool) -> String {
    if !plugin.works {
        return l10n().site_incompatible();
    }
    let features = core.site(&plugin.id).map(|site| site.info().features);
    let features = features.unwrap_or(Features::empty());
    let needs_login = features.contains(Features::NEEDS_ACCOUNT);
    let state = if !on {
        l10n().site_off()
    } else if core.needs_server(&plugin.id) {
        l10n().site_needs_server()
    } else if needs_login && !core.is_logged_in(&plugin.id) {
        l10n().site_needs_login()
    } else {
        where_shown(features)
    };
    let more = match (&plugin.source, plugin.skipped) {
        (PluginSource::OwnFile, _) => l10n().site_own_file(),
        (PluginSource::Repo(address), _)
            if !plugins.repos.iter().any(|repo| repo.address == *address) =>
        {
            l10n().site_without_repo()
        }
        (_, Some(skipped)) => l10n().site_went_back(skipped),
        _ => return state,
    };
    format!("{state}. {more}")
}

/// Where a site is that is turned on. RedGIFs, for example, has only shorts.
fn where_shown(features: Features) -> String {
    if features.contains(Features::SHORTS) && !features.contains(Features::SEARCH) {
        l10n().site_on_shorts()
    } else {
        l10n().site_on()
    }
}

/// Where a plugin is from.
pub fn plugin_source(source: &PluginSource) -> String {
    match source {
        PluginSource::App => l10n().plugin_from_app(),
        PluginSource::Repo(address) => l10n().plugin_from(bare(address)),
        PluginSource::OwnFile => l10n().plugin_from_file(),
    }
}

/// Which hosts the plugin of a site may connect to.
pub fn plugin_connects(core: &Core, id: &str) -> Option<String> {
    core.site(id).map(|site| {
        let hosts = site.server().map(bare).into_iter().map(str::to_owned);
        let mut hosts: Vec<_> = hosts.chain(site.info().site_hosts.iter().cloned()).collect();
        if core.needs_server(id) {
            hosts.push(l10n().install_own_server());
        }
        l10n().plugin_connects(list(&hosts))
    })
}

/// What someone agrees to with an update.
pub fn waiting_update(update: &WaitingUpdate) -> String {
    let WaitingUpdate { version, new_site_hosts, new_media_hosts } = update;
    let mut wants = Vec::new();
    if !new_site_hosts.is_empty() {
        wants.push(l10n().update_connects(list(new_site_hosts)));
    }
    if !new_media_hosts.is_empty() {
        wants.push(l10n().update_gets_media(list(new_media_hosts)));
    }
    let wants = wants.into_iter().reduce(|first, second| l10n().update_wants_both(first, second));
    l10n().update_asks(*version, wants.unwrap_or_default())
}

/// What someone should know before a plugin of someone else gets in. The first one is the question.
pub fn before_install(plugin: &PreparedPlugin) -> Vec<String> {
    let info = plugin.info();
    let mut connects = info.site_hosts.clone();
    if info.settings.iter().any(|setting| setting.kind == SettingKind::Server) {
        connects.push(l10n().install_own_server());
    }
    let mut hosts = l10n().install_connects(list(&connects));
    if !info.media_hosts.is_empty() {
        hosts += &format!(" {}", l10n().install_media(list(&info.media_hosts)));
    }
    vec![
        l10n().install_question(&info.name, bare(plugin.repo())),
        hosts,
        l10n().install_key(plugin.key()),
    ]
}

/// What there is to say about a plugin that isn't installed, and whether it can be.
pub fn about_offer(offer: &OfferedPlugin) -> (String, bool) {
    let from = l10n().plugin_from(bare(&offer.repo));
    if let Some(why) = offer.blocked {
        (format!("{from}. {}", blocked(&offer.name, why)), false)
    } else if offer.version.is_none() {
        (format!("{from}. {}", l10n().offer_incompatible()), false)
    } else {
        (from, true)
    }
}

/// What a repo is called.
pub fn repo_name(repo: &PluginRepo) -> &str {
    if repo.ours { "Curiosa" } else { bare(&repo.address) }
}

/// What there is to say about a repo.
pub fn about_repo(core: &Core, repo: &PluginRepo) -> String {
    let from = if repo.ours { l10n().repo_ours() } else { l10n().repo_yours() };
    let checked = match repo.checked {
        // The problem says more.
        Some(time) if repo.problem.is_some() => l10n().repo_tried(ago(time, core.library().now())),
        Some(time) => l10n().repo_checked(ago(time, core.library().now())),
        None => l10n().repo_not_checked(),
    };
    match repo.name {
        Some(_) => format!("{from}. {}. {checked}", l10n().repo_plugins(repo.plugins)),
        // It was never read.
        None => format!("{from}. {checked}"),
    }
}

/// `a, b, and c`.
fn list(words: &[String]) -> String {
    if words.is_empty() { l10n().install_nothing() } else { and(words) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(bare("https://git.example.org/a/b/"), "git.example.org/a/b");
    }

    #[test]
    fn sites_with_only_shorts_are_not_searched() {
        let both = Features::SHORTS | Features::SEARCH;
        assert_eq!(where_shown(both), l10n().site_on());
        assert_eq!(where_shown(Features::SHORTS), l10n().site_on_shorts());
    }

    #[test]
    fn updates_say_what_they_want() {
        let hosts = |hosts: &[&str]| hosts.iter().map(|host| host.to_string()).collect();
        let update = WaitingUpdate {
            version: 4,
            new_site_hosts: hosts(&["a.test"]),
            new_media_hosts: hosts(&["b.test", "c.test"]),
        };
        assert_eq!(
            waiting_update(&update),
            "Version 4 is there. It also wants to connect to a.test, where your login would be sent too, \
             and to get pictures and videos from b.test and c.test."
        );
    }
}
