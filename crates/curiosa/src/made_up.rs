use crate::plugins::*;
pub fn snapshot() -> Snapshot {
    let s = |x: &str| x.to_string();
    let velour = "https://git.example.org/velour/plugins";
    let site = |id: &str, name: &str, version, source, previous, update| Installed {
        id: s(id),
        name: s(name),
        version,
        source,
        previous,
        update,
    };
    let offer = |id: &str, name: &str, version, taken| Offer {
        repo: s(velour),
        id: s(id),
        name: s(name),
        version,
        taken,
    };
    Snapshot {
        sites: vec![
            site("alpha", "Alpha", 4, Source::App, None, None),
            site(
                "beta",
                "Beta",
                7,
                Source::Repo(Some(s(velour))),
                Some(6),
                Some(Update::Waiting {
                    version: 8,
                    hosts: vec![s("api.beta.example"), s("beta-video.example")],
                }),
            ),
            site(
                "lantern",
                "Lantern",
                3,
                Source::Repo(Some(s(velour))),
                None,
                Some(Update::Refused { version: 4, why: Refusal::OtherKey }),
            ),
            site("mine", "My own", 1, Source::File, None, None),
        ],
        offers: vec![
            offer("velour", "Velour", Some(9), None),
            offer("new", "Newer", None, None),
            offer("alpha", "Alpha", Some(2), Some(s("Alpha"))),
        ],
        repos: vec![
            Repo {
                address: s("https://github.com/ladysharkyshark/curiosa-plugins"),
                name: s("Curiosa's own plugins"),
                ours: true,
                checked: Some(crate::words::now() - 4000),
                problem: None,
                plugins: 2,
            },
            Repo {
                address: s(velour),
                name: s("Velour"),
                ours: false,
                checked: Some(crate::words::now() - 90000),
                problem: Some(s("It can't be reached. Curiosa tries again tomorrow.")),
                plugins: 4,
            },
        ],
    }
}
