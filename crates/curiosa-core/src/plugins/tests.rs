use super::*;

fn row(files: &[u32], went_back: Option<u32>, skipped: Option<u32>) -> InstalledRow {
    let file = |version: &u32| FileRow { version: *version, api: API.into(), ..FileRow::default() };
    InstalledRow {
        files: files.iter().map(file).collect(),
        went_back,
        skipped,
        ..InstalledRow::default()
    }
}

/// The versions in their order. Those that come with the app are negative.
fn order(row: &InstalledRow, bundled: Option<u32>) -> Vec<i64> {
    let version = |c: Candidate| i64::from(c.version) * if c.bundled { -1 } else { 1 };
    candidates(Some(row), bundled).into_iter().map(version).collect()
}

#[test]
fn uses_the_highest_version() {
    assert_eq!(order(&row(&[2, 3], None, None), Some(1)), [3, 2, -1]);
    assert_eq!(order(&row(&[2, 3], None, None), Some(4)), [-4, 3, 2]);
    // The one from the app, if they are equal.
    assert_eq!(order(&row(&[2, 3], None, None), Some(3)), [-3, 3, 2]);
    let mut others = row(&[2, 3, 4], None, None);
    others.files[1].waiting = true;
    others.files[2].api = "0.1".into();
    assert_eq!(order(&others, None), [2]);
}

#[test]
fn uses_the_version_that_someone_went_back_to() {
    assert_eq!(order(&row(&[2, 3], Some(2), Some(3)), Some(1)), [2, -1, 3]);
    // Twice, to the one from the app.
    assert_eq!(order(&row(&[2, 3], Some(1), Some(3)), Some(1)), [-1, 2, 3]);
    // Until there is a newer one, also with the app.
    assert_eq!(order(&row(&[2, 3], Some(2), Some(3)), Some(4)), [-4, 2, 3]);
    assert_eq!(order(&row(&[2, 3], Some(2), Some(3)), Some(3)), [2, -3, 3]);
}

#[test]
fn notices_new_hosts() {
    let list = |hosts: &[&str]| hosts.iter().map(|host| (*host).to_owned()).collect::<Vec<_>>();
    let present = Hosts { site: list(&["a.test"]), media: list(&["b.test"]) };
    let new = |site: &[&str], media: &[&str]| present.new_in(&list(site), &list(media));
    assert!(new(&["a.test"], &["b.test"]).is_empty());
    assert!(new(&[], &["a.test"]).is_empty());
    // It would get the login now.
    assert_eq!(new(&["a.test", "b.test"], &[]).site, ["b.test"]);
    assert_eq!(new(&["a.test"], &["*.b.test"]).media, ["*.b.test"]);
}
