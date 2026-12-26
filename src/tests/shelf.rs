use super::entry;
use crate::{capture::Captured, discs::{Disc, Pick}, model::merge, shelf::*, store::Store};

fn store() -> (tempfile::TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    for (v, seen) in [("5.0.9", "2025-11-02"), ("5.1.2", "2026-12-26"), ("5.1.1", "2026-12-04")] {
        s.add(&Captured { version: v.into(), collection: "CSDB-games".into(), seen: seen.into(), entries: vec![] }).unwrap();
        s.put("disc", v, &mixed(&["1", "2"])).unwrap();
    }
    s.put("parties", "5.1.2", &["Transmission64 2026"]).unwrap();
    (d, s)
}
fn mixed(keys: &[&str]) -> Disc { Disc { picks: keys.iter().map(|k| Pick { key: k.to_string(), reason: "Wildcard".into() }).collect(), ..Default::default() } }
fn look(s: &Store, search: &str) -> Vec<(String, Vec<String>)> { boxes(s, search).into_iter().map(|b| (b.name, b.disks.into_iter().map(|d| d.title).collect())).collect() }
fn row(name: &str, disks: &[&str]) -> (String, Vec<String>) { (name.into(), disks.iter().map(|d| d.to_string()).collect()) }

#[test]
fn discs_are_sorted_into_boxes_newest_first() {
    let (_d, s) = store();
    assert_eq!(look(&s, ""), [row("Mixed disks 2026", &["26 Dec 2026", "4 Dec 2026"]), row("Competitions 2026", &["Transmission64 2026"]), row("Mixed disks 2025", &["2 Nov 2025"])]);
    assert_eq!(look(&s, "transm"), [row("Competitions 2026", &["Transmission64 2026"])]);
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
    star_party(&s, "5.1.2", "Transmission64 2026").unwrap();
    assert!(star_release(&s, &r).unwrap());
    assert_eq!(look(&s, "")[0], row("Favourites", &["My favourites", "Transmission64 2026"]));
    assert!(!star_release(&s, &r).unwrap());
    assert_eq!(look(&s, "")[0], row("Favourites", &["Transmission64 2026"]));
}
