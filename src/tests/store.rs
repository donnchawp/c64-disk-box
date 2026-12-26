use super::entry;
use crate::{capture::Captured, store::Store};

fn update(version: &str, seen: &str, names: &[&str]) -> Captured {
    let entries = names.iter().enumerate().map(|(i, n)| { let mut e = entry("CSDB-demos-year", &format!("2026/A/{n}"), i as u32 + 1, n, "A", 2026); e.version = version.into(); e }).collect();
    Captured { version: version.into(), collection: "CSDB-demos-year".into(), seen: seen.into(), entries }
}

#[test]
fn capturing_the_same_list_twice_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    s.add(&update("5.1.2", "2026-12-26", &["X", "Y"])).unwrap();
    s.add(&update("5.1.2", "2026-12-30", &["X", "Y"])).unwrap();
    assert_eq!(s.releases("5.1.2").len(), 2);
    assert_eq!(s.versions(), [("5.1.2".to_string(), "2026-12-26".to_string())]);
}

#[test]
fn versions_sort_newest_first() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    for (v, day) in [("5.1.9", "2027-01-01"), ("5.1.10", "2027-02-01"), ("5.1.2", "2026-12-26")] { s.add(&update(v, day, &["X"])).unwrap(); }
    assert_eq!(s.versions().iter().map(|v| v.0.as_str()).collect::<Vec<_>>(), ["5.1.10", "5.1.9", "5.1.2"]);
}

#[test]
fn choices_survive_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("t.db");
    Store::open(&f).unwrap().put("liked", "Fairlight", &true).unwrap();
    assert_eq!(Store::open(&f).unwrap().get::<bool>("liked", "Fairlight"), Some(true));
    assert_eq!(Store::open(&f).unwrap().get::<bool>("liked", "Triad"), None);
}

#[test]
fn two_releases_with_the_same_name_and_group_are_both_kept() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("t.db");
    let list = Captured { version: "5.1.2".into(), collection: "CSDB-games".into(), seen: "2026-12-26".into(), entries: vec![entry("CSDB-games", "Bomb Jack/Shadow", 1, "Bomb Jack", "Shadow", 2026), entry("CSDB-games", "Bomb Jack/Shadow", 2, "Bomb Jack", "Shadow", 2026)] };
    // Data from the first version of the app, which kept only one of them.
    let c = rusqlite::Connection::open(&file).unwrap();
    c.execute_batch("CREATE TABLE updates(version TEXT PRIMARY KEY, seen TEXT NOT NULL); INSERT INTO updates VALUES('5.1.2', '2026-12-26');
        CREATE TABLE entries(version TEXT, collection TEXT, path TEXT, name TEXT, entry TEXT NOT NULL, PRIMARY KEY(version, collection, path, name));").unwrap();
    c.execute("INSERT INTO entries VALUES('5.1.2', 'CSDB-games', 'Bomb Jack/Shadow', 'Bomb Jack', ?)", [serde_json::to_string(&list.entries[0]).unwrap()]).unwrap();
    drop(c);
    let ids = |s: &Store| s.releases("5.1.2").iter().filter_map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(ids(&Store::open(&file).unwrap()), [1]);
    for _ in 0..2 { let s = Store::open(&file).unwrap(); s.add(&list).unwrap(); assert_eq!(ids(&s), [1, 2]) }
}
