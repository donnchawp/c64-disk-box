use crate::{assembly::Assembly, capture::Captured, csdb::{Absent, Fetch}, fresh::{arrived, shelf, Fetching, Item, List}, model::{Entry, Kind, Release}, store::Store};
use anyhow::{bail, Result};
use std::{cell::RefCell, fs, path::PathBuf, time::Duration};

fn item(id: u32, added: &str) -> Item { Item { id, category: 1, name: format!("Demo {id}"), group: "Ozone".into(), date: Some("1989-07-01".into()), added: added.into(), ai: false } }
fn ids(all: &[Item]) -> Vec<u32> { all.iter().map(|i| i.id).collect() }
fn store() -> (tempfile::TempDir, Store) { let d = tempfile::tempdir().unwrap(); let s = Store::open(&d.path().join("t.db")).unwrap(); (d, s) }
/// An update that brought these.
fn update(s: &Store, all: &[u32]) {
    let entries = all.iter().map(|i| Entry { version: "5.1.2".into(), collection: "CSDB-demos-year".into(), path: format!("2026/Demo {i}"), id: Some(*i), name: format!("Demo {i}"), group: "Ozone".into(), year: 2026 }).collect();
    s.add(&Captured { version: "5.1.2".into(), collection: "CSDB-demos-year".into(), seen: "2026-12-26".into(), entries }).unwrap();
}
fn list(all: &[(u32, &str)], more: bool) -> List { List { items: all.iter().map(|(i, d)| item(*i, d)).collect(), read: all.len(), more, ..Default::default() } }

#[test]
fn what_an_update_brought_is_not_new_even_if_it_was_added_the_same_day() {
    let (_d, s) = store();
    update(&s, &[3, 2, 1]);
    let (new, more) = list(&[(5, "2027-01-01 17:14"), (4, "2026-12-26 10:11"), (3, "2026-12-26 09:00"), (2, "2026-12-25 12:27"), (1, "2026-12-25 12:27")], true).since_update(&s);
    assert_eq!((ids(&new), more), (vec![5, 4], false));
}

#[test]
fn one_that_was_only_changed_since_does_not_end_the_list() {
    let (_d, s) = store();
    update(&s, &[9, 8]);
    let (new, more) = list(&[(12, "c"), (9, "b"), (11, "b"), (8, "a"), (10, "a")], true).since_update(&s);
    assert_eq!((ids(&new), more), (vec![12, 11, 10], true));
}

/// Between two answers, more may have been added at the top.
#[test]
fn checking_again_adds_what_is_new_and_loses_or_repeats_nothing() {
    let mut l = List::default();
    l.add((51..=100).rev().map(|i| item(i, &format!("{i:03}"))).collect(), 50, true);
    l.add((1..=50).rev().map(|i| item(i, &format!("{i:03}"))).collect(), 50, false);
    assert_eq!((l.items.len(), l.read, l.more), (100, 100, true));
    // Three new ones, and 60 has been changed, which puts it at the top.
    let mut page = vec![item(103, "103"), item(102, "102"), item(101, "101"), item(60, "101")];
    page.extend((54..=100).rev().filter(|i| *i != 60).map(|i| item(i, &format!("{i:03}"))));
    l.add(page, 50, true);
    let mut all = ids(&l.items);
    assert_eq!((all.len(), l.read, all[3]), (103, 103, 60));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 103);
    // After a long time nothing is shared, and what lies between isn't known.
    l.add((201..=250).rev().map(|i| item(i, &format!("{i:03}"))).collect(), 50, true);
    assert_eq!((l.items.len(), l.read), (50, 50));
}

#[test]
fn one_keeps_its_own_date_and_goes_by_csdbs_number() {
    let r = item(7, "2027-01-01 17:14").release();
    assert_eq!((r.key.as_str(), r.id, r.year, r.kind), ("7", Some(7), 1989, Kind::Demo));
}

/// Assembly64's server with one release, number 7 among the demos.
#[derive(Default)]
struct Server { files: Vec<(&'static str, usize, Vec<u8>)>, absent: bool, asked: RefCell<Vec<String>> }
impl Fetch for Server {
    fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { panic!("CSDb wasn't meant to be asked") }
    fn assembly(&self, url: &str) -> Result<Vec<u8>> {
        self.asked.borrow_mut().push(url.into());
        if self.absent { return Err(Absent.into()) }
        if url.contains("/aql/") { return Ok(b"[]".to_vec()) }
        if url.ends_with("/search/entries/7/1") {
            let all: Vec<_> = self.files.iter().enumerate().map(|(i, f)| serde_json::json!({ "id": i, "path": f.0, "size": f.1, "date": 1 })).collect();
            return Ok(serde_json::to_vec(&serde_json::json!({ "contentEntry": all }))?)
        }
        let Some(n) = url.split("/search/bin/7/1/").nth(1) else { bail!("no such address: {url}") };
        Ok(self.files[n.parse::<usize>()?].2.clone())
    }
}
struct World { dir: tempfile::TempDir, store: Store, server: Server, app: Assembly }
impl World {
    fn new(files: Vec<(&'static str, usize, Vec<u8>)>) -> World { let (dir, store) = store(); World { dir, store, server: Server { files, ..Default::default() }, app: Assembly::new(Duration::ZERO) } }
    fn downloads(&self) -> PathBuf { self.dir.path().join("Downloads") }
    fn fetch(&mut self) -> Result<()> {
        let (mut f, d) = (Fetching::new(release()), self.downloads());
        while f.step(&mut self.app, &self.store, &self.server, &d)?.is_some() {}
        Ok(())
    }
    fn runs(&self) -> Vec<String> { shelf(&self.downloads()).files(&release()).iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect() }
}
fn release() -> Release { item(7, "").release() }
fn whole(name: &'static str) -> (&'static str, usize, Vec<u8>) { (name, 4, b"data".to_vec()) }

#[test]
fn a_release_is_fetched_once_with_every_side_and_nothing_that_cannot_run() {
    let mut w = World::new(vec![whole("side1.d64"), whole("readme.txt"), whole("more/side2.d64"), whole("extra.reu")]);
    w.fetch().unwrap();
    assert_eq!(w.runs(), ["side1.d64", "side2.d64"]);
    assert_eq!(shelf(&w.downloads()).memory(&release(), None).len(), 1);
    assert_eq!(w.server.asked.borrow().len(), 4);
    w.fetch().unwrap();
    assert_eq!(w.server.asked.borrow().len(), 4);
}

#[test]
fn nothing_is_kept_unless_every_file_is_whole() {
    let mut w = World::new(vec![whole("a.d64"), ("b.d64", 9, b"cut".to_vec())]);
    assert!(w.fetch().is_err());
    assert!(w.runs().is_empty());
    w.server.files[1] = whole("b.d64");
    w.fetch().unwrap();
    assert_eq!(w.runs(), ["a.d64", "b.d64"]);
}

#[test]
fn a_file_too_big_to_be_right_is_not_asked_for() {
    let mut w = World::new(vec![("a.d64", 50_000_000, vec![])]);
    assert!(w.fetch().is_err());
    assert_eq!(w.server.asked.borrow().len(), 1);
}

#[test]
fn a_file_cannot_be_put_outside_its_folder_or_over_another() {
    for bad in ["../a.d64", "/tmp/a.d64", "x/../../a.d64", "x//a.d64"] { assert!(World::new(vec![whole(bad)]).fetch().is_err(), "{bad}") }
    let mut w = World::new(vec![whole("..\\a.d64"), whole("C:a.d64"), whole("NUL.d64")]);
    w.fetch().unwrap();
    let there: Vec<_> = fs::read_dir(w.downloads().join("1/7")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert!(there.len() == 3 && !there.iter().any(|n| n.contains(['\\', ':']) || n.starts_with("NUL") || n.starts_with('.')), "{there:?}");
    assert!(World::new(vec![whole("a?.d64"), whole("a*.d64")]).fetch().is_err());
}

#[test]
fn releases_without_files_do_not_stop_it_asking_about_others() {
    let mut w = World::new(vec![whole("a.d64")]);
    w.server.absent = true;
    for _ in 0..4 { assert!(w.fetch().unwrap_err().is::<Absent>()) }
    w.server.absent = false;
    w.fetch().unwrap();
}

#[test]
fn once_an_update_brings_it_the_librarys_own_is_used() {
    let (_d, s) = store();
    assert_eq!(arrived(&s, &release()), release());
    update(&s, &[7]);
    let now = arrived(&s, &release());
    assert_eq!((now.key.as_str(), now.entries[0].collection.as_str()), ("7", "CSDB-demos-year"));
}

/// The server gives 1 January when it only knows the year.
#[test]
fn a_release_known_only_by_its_year_does_not_claim_a_day() {
    let on = |date: &str| Item { date: Some(date.into()), ..item(7, "2027-01-02 17:14") }.day();
    assert_eq!((on("1993-01-01"), on("1989-07-01"), on("2027-01-01")), ("1993".to_string(), "1989-07-01".into(), "2027-01-01".into()));
}

/// One that was changed goes back to the top, which says nothing about what lies below it.
#[test]
fn a_gap_is_not_hidden_by_one_that_was_only_changed() {
    let mut l = List::default();
    l.add((1..=40).rev().map(|i| item(i, &format!("{i:03}"))).collect(), 40, true);
    let mut page = vec![item(20, "300")];
    page.extend((251..=299).rev().map(|i| item(i, &format!("{i:03}"))));
    l.add(page, 50, true);
    assert_eq!((l.items.len(), l.read, l.more), (50, 50, true));
}

#[test]
fn long_names_and_deep_folders_still_give_something_to_run() {
    let long: &'static str = Box::leak(format!("{}.d64", "x".repeat(200)).into_boxed_str());
    let mut w = World::new(vec![whole(long), whole("a/b/c/d/e/side2.d64")]);
    w.fetch().unwrap();
    assert_eq!(w.runs().len(), 2);
}
