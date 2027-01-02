use super::entry;
use crate::{capture::Captured, discs::{Disc, Pick}, model::{merge, Kind, Release}, shelf::*, store::Store};

fn store() -> (tempfile::TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    for (v, seen) in [("5.0.9", "2025-11-02"), ("5.1.2", "2026-12-26"), ("5.1.1", "2026-12-04")] {
        s.add(&Captured { version: v.into(), collection: "CSDB-games".into(), seen: seen.into(), entries: vec![] }).unwrap();
        s.put("disc", v, &mixed(&["1", "2"])).unwrap();
    }
    s.put("competitions", "5.1.2", &[(2026, "Transmission64 2026")]).unwrap();
    (d, s)
}
fn mixed(keys: &[&str]) -> Disc { Disc { picks: keys.iter().map(|k| Pick { key: k.to_string(), reason: "Wildcard".into(), ..Default::default() }).collect(), ..Default::default() } }
fn look(s: &Store, search: &str) -> Vec<(String, Vec<String>)> { boxes(s, search).into_iter().map(|b| (b.name, b.disks.into_iter().map(|d| d.title).collect())).collect() }
fn row(name: &str, disks: &[&str]) -> (String, Vec<String>) { (name.into(), disks.iter().map(|d| d.to_string()).collect()) }

#[test]
fn whats_new_holds_only_what_the_latest_update_brought() {
    let (_d, s) = store();
    s.put("competitions", "5.1.1", &[(2026, "Arok 2026")]).unwrap();
    assert_eq!(look(&s, ""), [row("What's new", &["Mixed disk", "Transmission64 2026"])]);
    assert_eq!(look(&s, "transm"), [row("What's new", &["Transmission64 2026"])]);
    // The next one takes its place once its disk is ready, with or without competitions.
    s.add(&Captured { version: "5.1.10".into(), collection: "CSDB-games".into(), seen: "2027-01-03".into(), entries: vec![] }).unwrap();
    assert_eq!(boxes(&s, "")[0].disks[0].what, What::Mixed("5.1.2".into()));
    s.put("disc", "5.1.10", &mixed(&["3"])).unwrap();
    assert_eq!(boxes(&s, "")[0].disks.iter().map(|d| d.what.clone()).collect::<Vec<_>>(), [What::Mixed("5.1.10".into())]);
}

#[test]
fn starred_disc_keeps_its_picks_when_another_is_made() {
    let (_d, s) = store();
    assert!(star_mixed(&s, "5.1.2").unwrap());
    s.put("disc", "5.1.2", &mixed(&["8", "9"])).unwrap();
    let kept = |s: &Store| boxes(s, "").into_iter().filter(|b| b.name == "Favourites").flat_map(|b| b.disks).collect::<Vec<_>>();
    let What::Kept(key) = kept(&s)[0].what.clone() else { panic!("not a kept disk") };
    assert_eq!(s.get::<Kept>("starred disc", &key).unwrap().disc, mixed(&["1", "2"]));
    // The new disc can be kept as well, and taking its star off leaves the first alone.
    assert!(star_mixed(&s, "5.1.2").unwrap());
    assert_eq!(kept(&s).len(), 2);
    assert!(!star_mixed(&s, "5.1.2").unwrap());
    assert_eq!(kept(&s).len(), 1);
}

#[test]
fn starred_releases_share_one_disc_at_the_front() {
    let (_d, s) = store();
    let r = merge(vec![entry("CSDB-games", "Bomb Jack/Shadow", 5, "Bomb Jack", "Shadow", 2026)]).remove(0);
    star_party(&s, 2026, "Transmission64 2026").unwrap();
    assert!(star_release(&s, &r).unwrap());
    assert_eq!(look(&s, "")[0], row("Favourites", &["My favourites", "Transmission64 2026"]));
    assert!(!star_release(&s, &r).unwrap());
    assert_eq!(look(&s, "")[0], row("Favourites", &["Transmission64 2026"]));
}

#[test]
fn a_competition_has_one_star_wherever_it_is_opened() {
    let (_d, s) = store();
    let from_update = What::Party { year: 2026, name: "Transmission64 2026".into(), version: Some("5.1.2".into()) };
    // Another folder may spell it differently.
    let from_library = What::Party { year: 2026, name: "TRANSMISSION64 2026".into(), version: None };
    assert!(star_party(&s, 2026, "Transmission64 2026").unwrap());
    assert!(starred(&s, &from_update) && starred(&s, &from_library));
    assert!(!starred(&s, &What::Party { year: 2025, name: "Transmission64 2026".into(), version: None }));
    assert!(!star_party(&s, 2026, "TRANSMISSION64 2026").unwrap());
    assert!(!starred(&s, &from_update));
}

#[test]
fn competition_stars_from_older_versions_are_kept() {
    let (_d, s) = store();
    s.add(&Captured { version: "5.1.2".into(), collection: "CSDB-demos-year-party-group".into(), seen: "2026-12-26".into(), entries: vec![entry("CSDB-demos-year-party-group", "2021/Transmission64/C64 Demo/01. X", 1, "Dream", "X", 2021)] }).unwrap();
    let old = |v: &str, n: &str| serde_json::json!({ "what": { "Party": { "version": v, "name": n } }, "title": n, "disc": { "picks": [], "seen": [] } });
    // The year is in the update's list, or else in the name.
    for (v, n) in [("5.1.2", "Transmission64"), ("5.0.1", "Zoo 2024")] { s.put("starred disc", &format!("{v}|{n}"), &old(v, n)).unwrap() }
    // The box of an update's competitions was kept by name alone.
    s.add(&Captured { version: "5.1.1".into(), collection: "CSDB-demos-year-party-group".into(), seen: "2026-12-04".into(), entries: (1..=6).map(|i| entry("CSDB-demos-year-party-group", &format!("2026/Arok 2026/C64 Demo/0{i}. X"), 10 + i, "Sleep", "X", 2026)).collect() }).unwrap();
    s.put("parties", "5.1.1", &["Arok 2026"]).unwrap();
    bring_up_to_date(&s).unwrap();
    for (year, name) in [(2021, "Transmission64"), (2024, "Zoo 2024")] { assert!(starred(&s, &What::Party { year, name: name.into(), version: None }), "{name}") }
    assert_eq!(look(&s, "")[0], row("Favourites", &["Transmission64", "Zoo 2024"]));
    assert_eq!(s.get::<Vec<(i32, String)>>("competitions", "5.1.1").unwrap(), [(2026, "Arok 2026".to_string())]);
}

/// Saves a disk of one demo from 1988.
fn old_disk(s: &Store, made: u64, name: &str) -> Release {
    let r = Release { key: format!("0|{name}|light"), id: None, name: name.into(), group: "Light".into(), year: 1988, kind: Kind::Demo, entries: vec![] };
    let disc = Disc { picks: vec![Pick { key: r.key.clone(), reason: "Wildcard".into(), versions: 1, ..Default::default() }], seen: [r.key.clone(), "game commando".into()].into(), ..Default::default() };
    s.put(OLD, "1988", &OldDisk { made, disc, releases: vec![r.clone()] }).unwrap();
    r
}

#[test]
fn a_starred_old_disk_outlives_the_next_one() {
    let (_d, s) = store();
    old_disk(&s, 1, "first");
    assert!(star_old(&s, 1988).unwrap() && starred(&s, &What::Old(1988)));
    old_disk(&s, 2, "second");
    assert!(!starred(&s, &What::Old(1988)));
    let kept = boxes(&s, "").remove(0).disks.remove(0);
    let What::Kept(key) = kept.what else { panic!("{kept:?}") };
    let k: Kept = s.get(DISCS, &key).unwrap();
    assert_eq!((k.releases[0].name.as_str(), k.disc.picks[0].key.as_str()), ("first", "0|first|light"));
}

#[test]
fn an_old_disk_follows_a_pick_whose_key_changes() {
    let (_d, s) = store();
    let r = old_disk(&s, 1, "first");
    star_old(&s, 1988).unwrap();
    let moved = follow(&s, &|k| (k == r.key).then(|| "555".to_string())).unwrap();
    assert_eq!(moved, [(r.key.clone(), "555".to_string())]);
    let now: OldDisk = s.get(OLD, "1988").unwrap();
    assert_eq!((now.disc.picks[0].key.as_str(), now.releases[0].key.as_str(), now.releases[0].id), ("555", "555", Some(555)));
    // It has still been seen, by its new name.
    assert_eq!(now.disc.seen, ["555".to_string(), "game commando".into()].into());
    assert!(starred(&s, &What::Old(1988)));
    let k = s.all::<Kept>(DISCS).remove(0).1;
    assert_eq!((k.disc, k.releases), (now.disc, now.releases));
}

#[test]
fn a_mixed_disk_follows_its_pick_from_the_charts() {
    let (_d, s) = store();
    let r = old_disk(&s, 1, "charted");
    s.add(&crate::capture::Captured { version: "5.1.2".into(), collection: "CSDB-demos".into(), seen: "2026-12-26".into(), entries: vec![] }).unwrap();
    s.put("disc", "5.1.2", &Disc { extra: vec![r.clone()], seen: ["1|gem|grp".to_string()].into(), ..mixed(&["1|gem|grp", &r.key]) }).unwrap();
    star_mixed(&s, "5.1.2").unwrap();
    let star = s.all::<Kept>(DISCS).remove(0).0;
    // The rest are found in their update's list, which keeps the old key.
    follow(&s, &|k| if k == r.key { Some("555".into()) } else { (k == "1|gem|grp").then(|| "900".into()) }).unwrap();
    let now: Disc = s.get("disc", "5.1.2").unwrap();
    assert_eq!((now.picks[1].key.as_str(), now.extra[0].key.as_str(), now.extra[0].id), ("555", "555", Some(555)));
    assert_eq!((now.picks[0].key.as_str(), now.seen.contains("1|gem|grp")), ("1|gem|grp", true));
    assert!(starred(&s, &What::Mixed("5.1.2".into())));
    // It may be open, so it keeps its own name.
    assert_eq!(s.all::<Kept>(DISCS).into_iter().map(|(k, d)| (k, d.disc)).collect::<Vec<_>>(), [(star, now)]);
}

#[test]
fn disks_starred_before_this_still_open() {
    let k: Kept = serde_json::from_str(r#"{"what":{"Mixed":"5.1.2"},"title":"26 Dec 2026","disc":{"picks":[],"seen":[]}}"#).unwrap();
    assert_eq!(k.what, What::Mixed("5.1.2".into()));
}

#[test]
fn a_disk_made_while_keys_are_followed_is_kept() {
    let (_d, s) = store();
    let old = old_disk(&s, 1, "first");
    star_old(&s, 1988).unwrap();
    // Meanwhile another disk is made, and the star is taken off the first.
    follow(&s, &|k| (k == old.key).then(|| { let _ = s.remove(DISCS, "old 1988 1"); old_disk(&s, 2, "second"); "555".into() })).unwrap();
    assert_eq!(s.get::<OldDisk>(OLD, "1988").unwrap().releases[0].name, "second");
    assert!(!s.has(DISCS, "old 1988 1"));
}
