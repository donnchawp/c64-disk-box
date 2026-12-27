use crate::{discs::Rng, folders, index::{Index, Query}, intros::*, library::Library, shelf, store::Store};
use std::{cell::Cell, collections::HashSet, fs, path::PathBuf};

struct World { dir: tempfile::TempDir, i: Index, lib: Library }
impl World {
    fn new(files: &[(&str, &str)]) -> World {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library { root: dir.path().join("lib"), folders: [("C64ORG-intros", "Org"), ("CSDB-intros", "Csdb")].map(|(a, b)| (a.to_string(), b.to_string())).into() };
        for f in ["Org", "Csdb"] { fs::create_dir_all(lib.root.join(f)).unwrap() }
        let w = World { i: Index::open(&dir.path().join("library.db")).unwrap(), lib, dir };
        for (f, holds) in files { w.put(f, holds) }
        w.read("1");
        w
    }
    fn at(&self, f: &str) -> PathBuf { self.lib.root.join(f) }
    fn put(&self, f: &str, holds: &str) { fs::create_dir_all(self.at(f).parent().unwrap()).unwrap(); fs::write(self.at(f), holds).unwrap() }
    fn read(&self, mark: &str) {
        for c in COLLECTIONS { self.i.replace(c, mark, &folders::read(&self.lib, c, &|| false).unwrap()).unwrap() }
        assert!(find(&self.i, &self.lib, &|| false, &|| ()).unwrap());
    }
    /// The names of the next few, remembering what was shown.
    fn show(&self, n: usize, shown: &mut HashSet<String>, seed: u64) -> Vec<(String, String)> {
        let (mut rng, mut last) = (Rng(seed), String::new());
        (0..n).map(|_| {
            let (r, again) = next(&list(&self.i).unwrap(), shown, &HashSet::new(), &last, &mut rng).unwrap();
            if again { shown.clear() }
            shown.insert(r.key);
            last = r.group.clone();
            (r.name, r.group)
        }).collect()
    }
}

#[test]
fn only_programs_count_and_identical_ones_count_once() {
    let w = World::new(&[("Org/F/Faction_ The [TF]/Faction The [TF]_0.prg", "same"), ("Csdb/T/The Faction/tf-01.prg", "same"), ("Csdb/T/The Faction/tf-02.PRG", "other"),
        ("Csdb/T/The Faction/disk.d64", "disk"), ("Csdb/T/The Faction/tape.t64", "tape"), ("Csdb/T/The Faction/tune.sid", "tune")]);
    assert_eq!((count(&w.i).unwrap(), w.i.look(&Query::Intros).unwrap().all_items), (2, 2));
    for seed in 0..10 {
        let mut all = w.show(2, &mut HashSet::new(), seed);
        all.sort();
        assert_eq!(all, [("tf-01".to_string(), "The Faction".to_string()), ("tf-02".into(), "The Faction".into())]);
    }
}

#[test]
fn a_changed_collection_is_looked_through_again() {
    let w = World::new(&[("Org/A/Ash/Ash_0.prg", "a"), ("Csdb/B/Bit/b.prg", "b")]);
    assert!(!find(&w.i, &w.lib, &|| false, &|| ()).unwrap());
    fs::remove_file(w.at("Csdb/B/Bit/b.prg")).unwrap();
    w.put("Csdb/B/Bit/c.prg", "c");
    w.put("Csdb/B/Bit/d.prg", "d");
    w.read("2");
    let mut all: Vec<_> = w.show(3, &mut HashSet::new(), 1).into_iter().map(|n| n.0).collect();
    all.sort();
    assert_eq!((count(&w.i).unwrap(), all), (3, vec!["Ash_0".to_string(), "c".into(), "d".into()]));
}

#[test]
fn a_search_that_was_interrupted_carries_on() {
    let files: Vec<(String, String)> = (0..100).map(|n| (format!("Csdb/A/Group {n}/i.prg"), n.to_string())).collect();
    let w = World::new(&[]);
    for (f, h) in &files { w.put(f, h) }
    w.i.replace("CSDB-intros", "2", &folders::read(&w.lib, "CSDB-intros", &|| false).unwrap()).unwrap();
    let batches = Cell::new(0);
    assert!(find(&w.i, &w.lib, &|| batches.get() > 0, &|| batches.set(1)).is_err());
    let some = count(&w.i).unwrap();
    assert!(some > 0 && some < 100, "{some}");
    // Having seen those isn't having seen everything.
    let shown = w.i.0.prepare("SELECT key FROM intros").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
    assert!(!next(&list(&w.i).unwrap(), &shown, &HashSet::new(), "", &mut Rng(1)).unwrap().1);
    find(&w.i, &w.lib, &|| false, &|| ()).unwrap();
    assert_eq!(count(&w.i).unwrap(), 100);
}

#[test]
fn nothing_repeats_until_everything_was_shown() {
    let files: Vec<(String, String)> = (0..12).map(|n| (format!("Csdb/G/Group {}/i{n}.prg", n % 4), n.to_string())).collect();
    let w = World::new(&files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
    for seed in 0..10 {
        let mut shown = HashSet::new();
        let all = w.show(24, &mut shown, seed);
        for round in all.chunks(12) { assert_eq!(round.iter().collect::<HashSet<_>>().len(), 12) }
    }
}

#[test]
fn a_group_never_comes_twice_in_a_row_if_there_is_a_choice() {
    let files: Vec<(String, String)> = (0..40).map(|n| (format!("Csdb/G/{}/i{n}.prg", if n < 30 { "Big" } else { "Small" }), n.to_string())).collect();
    let w = World::new(&files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
    for seed in 0..10 {
        let all = w.show(40, &mut HashSet::new(), seed);
        // Only once the small group has run out.
        let end = all.iter().rposition(|i| i.1 == "Small").unwrap();
        assert!(all[..=end].windows(2).all(|p| p[0].1 != p[1].1), "{all:?}");
    }
}

#[test]
fn a_starred_intro_is_found_again_when_its_file_is_renumbered() {
    let w = World::new(&[("Org/A/Ash/Ash_0.prg", "first"), ("Org/A/Ash/Ash_1.prg", "second")]);
    let s = Store::open(&w.dir.path().join("disks.db")).unwrap();
    let first = list(&w.i).unwrap().all.into_iter().find(|r| r.name == "Ash_0").unwrap();
    shelf::star_release(&s, &first).unwrap();
    assert_eq!(w.lib.files(&first), [w.at("Org/A/Ash/Ash_0.prg")]);
    w.put("Org/A/Ash/Ash_0.prg", "new");
    w.put("Org/A/Ash/Ash_2.prg", "first");
    // Even before the update has been looked through, it mustn't run what has its name now.
    let index = w.dir.path().join("library.db");
    assert!(as_it_was(&index, &w.lib, &first).is_none());
    w.read("2");
    assert_eq!(as_it_was(&index, &w.lib, &first).unwrap().name, "Ash_2");
    follow_stars(&s, &w.i).unwrap();
    let now = s.all::<crate::model::Release>(shelf::RELEASES);
    assert_eq!((now.len(), fs::read_to_string(&w.lib.files(&now[0].1)[0]).unwrap()), (1, "first".to_string()));
}

#[test]
fn a_file_that_has_gone_is_passed_over() {
    let w = World::new(&[("Org/A/Ash/Ash_0.prg", "a"), ("Csdb/B/Bit/b.prg", "b")]);
    fs::remove_file(w.at("Org/A/Ash/Ash_0.prg")).unwrap();
    let to = w.dir.path().join("Show/1.prg");
    for seed in 0..6 { assert_eq!(prepare(&w.dir.path().join("library.db"), &w.lib, &HashSet::new(), "", &mut Rng(seed), &to).unwrap().0.name, "b") }
    assert_eq!(fs::read_to_string(&to).unwrap(), "b");
}

#[test]
fn a_renumbered_file_is_not_shown_as_the_one_it_replaced() {
    let w = World::new(&[("Org/A/Ash/Ash_0.prg", "a"), ("Csdb/B/Bit/b.prg", "b")]);
    w.put("Org/A/Ash/Ash_0.prg", "something else");
    let to = w.dir.path().join("Show/1.prg");
    for seed in 0..6 { assert_eq!(prepare(&w.dir.path().join("library.db"), &w.lib, &HashSet::new(), "", &mut Rng(seed), &to).unwrap().0.name, "b") }
}

#[test]
fn an_update_leaves_something_to_show_while_it_is_looked_through() {
    let w = World::new(&[("Csdb/A/Ash/a.prg", "a"), ("Csdb/B/Bit/b.prg", "b")]);
    fs::remove_dir_all(w.at("Csdb/B/Bit")).unwrap();
    w.i.replace("CSDB-intros", "2", &folders::read(&w.lib, "CSDB-intros", &|| false).unwrap()).unwrap();
    assert_eq!(count(&w.i).unwrap(), 2);
    find(&w.i, &w.lib, &|| false, &|| ()).unwrap();
    assert_eq!(count(&w.i).unwrap(), 1);
    // A collection that is removed takes its intros with it, and has them again if it comes back.
    w.i.forget("CSDB-intros").unwrap();
    assert_eq!(count(&w.i).unwrap(), 0);
    w.i.replace("CSDB-intros", "2", &folders::read(&w.lib, "CSDB-intros", &|| false).unwrap()).unwrap();
    find(&w.i, &w.lib, &|| false, &|| ()).unwrap();
    assert_eq!(count(&w.i).unwrap(), 1);
}
