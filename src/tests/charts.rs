use super::{entry, touch};
use crate::{assembly::known_number, charts::{Chart, Listed}, csdb::{Csdb, Fetch}, discs::Disc, folders::Copy, index::Index, library::Library, model::Entry, store::Store, worker::{Ask, Keeper, News}};
use anyhow::{bail, Result};
use std::{collections::HashSet, sync::{Arc, Mutex}, time::Duration};

/// Assembly64's server, which gives this answer for any chart.
#[derive(Clone, Default)]
struct Server { says: Arc<Mutex<Option<String>>>, asked: Arc<Mutex<Vec<String>>> }
impl Fetch for Server {
    fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { bail!("CSDb is down") }
    fn assembly(&self, url: &str) -> Result<Vec<u8>> {
        self.asked.lock().unwrap().push(url.into());
        match &*self.says.lock().unwrap() { Some(s) => Ok(s.clone().into()), None => bail!("it is down") }
    }
}
fn answer(all: &[(u32, &str, f32)]) -> String { format!("[{}]", all.iter().map(|(id, name, score)| format!(r#"{{"category":1,"id":"{id}","name":"{name}","siteRating":{score}}}"#)).collect::<Vec<_>>().join(",")) }

const TOP: &str = "CSDB-demos-top200";
const DEMOS: &str = "CSDB-demos";
struct World { dir: tempfile::TempDir, server: Server }
impl World {
    /// A library with these demos: the collection, the path, the title and the group.
    fn new(all: &[(&str, &str, &str, &str)], lists: &[Entry]) -> World {
        let w = World { dir: tempfile::tempdir().unwrap(), server: Server::default() };
        std::fs::create_dir_all(w.at("Data")).unwrap();
        let i = Index::open(&w.at("Data/library.db")).unwrap();
        for c in all.iter().map(|a| a.0).collect::<HashSet<_>>() {
            let copies: Vec<Copy> = all.iter().filter(|a| a.0 == c).map(|a| Copy { path: a.1.into(), title: Some(a.2.into()), group: Some(a.3.to_string()).filter(|g| !g.is_empty()), year: 0, label: String::new(), files: vec![] }).collect();
            i.replace(c, "1", &copies).unwrap();
        }
        i.combine(lists).unwrap();
        for a in all { touch(&w.at("lib"), &format!("{}/{}/a.d64", a.0, a.1)) }
        w
    }
    fn at(&self, p: &str) -> std::path::PathBuf { self.dir.path().join(p) }
    /// Reads these folders into the index, as they are now.
    fn read(&self, collection: &str, all: &[(&str, &str)]) {
        let i = Index::open(&self.at("Data/library.db")).unwrap();
        let copies: Vec<Copy> = all.iter().map(|a| Copy { path: a.0.into(), title: Some(a.1.into()), group: None, year: 0, label: String::new(), files: vec![] }).collect();
        i.replace(collection, "2", &copies).unwrap();
        i.combine(&[]).unwrap();
    }
    /// Lets a worker look in the library again, until it has had that much to say.
    fn look_again(&self, news: usize) {
        let ((ask, asks), (tell, told)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        ask.send(Ask::FindCharts).unwrap();
        let k = self.keeper();
        let t = std::thread::spawn(move || k.run(asks, move |n| if matches!(n, News::Chart { .. } | News::Found(_)) { let _ = tell.send(n); }));
        for _ in 0..news { told.recv_timeout(Duration::from_secs(5)).expect("news"); }
        drop(ask);
        t.join().unwrap();
    }
    fn says(&self, all: &[(u32, &str, f32)]) { *self.server.says.lock().unwrap() = Some(answer(all)) }
    fn keeper(&self) -> Keeper<Server> {
        let folders = [TOP, DEMOS, "CSDB-demos-year"].map(|c| (c.to_string(), c.to_string())).into();
        Keeper::new(Store::open(&self.at("Data/disks.db")).unwrap(), Some(Library { root: self.at("lib"), folders }), Csdb::new(self.server.clone(), Duration::ZERO), self.at("tmp"), self.at("Pictures"))
    }
    /// The chart once it has been asked for: each place, its name and the group of the library's own.
    fn chart(&self) -> Vec<(u32, String, Option<String>)> {
        let mut k = self.keeper();
        k.check_chart(Chart::Demos, true).unwrap();
        seen(&k.store)
    }
}
fn seen(s: &Store) -> Vec<(u32, String, Option<String>)> { Listed::load(s, Chart::Demos).places.into_iter().map(|p| (p.place, p.name, p.release.map(|r| r.group))).collect() }
fn row(place: u32, name: &str, group: Option<&str>) -> (u32, String, Option<String>) { (place, name.into(), group.map(Into::into)) }

#[test]
fn a_chart_keeps_the_servers_order_and_leaves_out_only_what_it_cannot_use() {
    let w = World::new(&[], &[]);
    *w.server.says.lock().unwrap() = Some(r#"[{"category":1,"id":"5","name":"Second best","siteRating":9.86},{"category":1,"id":"6","siteRating":9.8},{"category":99,"id":"7","name":"Odd","siteRating":9.8},{"category":1,"id":"3","name":"Last"}]"#.into());
    assert_eq!(w.chart(), [row(1, "Second best", None), row(4, "Last", None)]);
    let l = Listed::load(&w.keeper().store, Chart::Demos);
    assert_eq!((l.places[0].score, l.places[1].score, l.places[0].to_run().unwrap().key.as_str()), (Some(9.86), None, "5"));
    assert!(l.asked > 0);
    assert_eq!(*w.server.asked.lock().unwrap(), ["https://hackerswithstyle.se/leet/charts/demos"]);
}

#[test]
fn a_bad_or_empty_answer_leaves_the_last_chart_alone() {
    let w = World::new(&[], &[]);
    w.says(&[(1, "Good", 9.9)]);
    w.chart();
    for bad in [Some("[]"), Some("<html>"), Some(r#"[{"category":1,"id":"x","name":"No number"}]"#), None] {
        *w.server.says.lock().unwrap() = bad.map(Into::into);
        let mut k = w.keeper();
        assert!(k.check_chart(Chart::Demos, true).is_err(), "{bad:?}");
        assert_eq!(seen(&k.store), [row(1, "Good", None)], "{bad:?}");
        // A chart that is no use says nothing about the rest of the server.
        if bad.is_some() { w.says(&[(1, "Good", 9.9)]); k.check_chart(Chart::Demos, true).unwrap(); }
    }
}

#[test]
fn the_folder_is_shown_if_the_server_never_answered() {
    let w = World::new(&[(TOP, "002. Next Level", "Next Level", ""), (TOP, "001. (9.7) The Lab", "The Lab", ""), (DEMOS, "E/Elysium/The Lab", "The Lab", "Elysium")], &[]);
    let mut k = w.keeper();
    assert!(k.check_chart(Chart::Demos, true).is_err());
    assert_eq!(seen(&k.store), [row(1, "The Lab", Some("Elysium")), row(2, "Next Level", Some(""))]);
    let l = Listed::load(&k.store, Chart::Demos);
    assert_eq!((l.asked, l.places[0].score, l.places[1].score), (0, Some(9.7), None));
}

#[test]
fn a_shared_name_is_settled_by_the_charts_own_folder_or_not_at_all() {
    let two = [(DEMOS, "F/Fairlight/1337", "1337", "Fairlight"), (DEMOS, "O/Other/1337", "1337", "Other"), (DEMOS, "B/Booze/Mojo", "Mojo", "Booze")];
    let w = World::new(&two, &[]);
    w.says(&[(1, "1337", 9.7), (2, "Mojo", 9.6)]);
    assert_eq!(w.chart(), [row(1, "1337", None), row(2, "Mojo", Some("Booze"))]);
    let w = World::new(&[two[0], two[1], (TOP, "004. 1337", "1337", "")], &[]);
    w.says(&[(1, "1337", 9.7)]);
    assert!(w.chart()[0].2.is_some());
    // If the chart has the name twice, the folder can't say which is which.
    let w = World::new(&[(TOP, "004. 1337", "1337", "")], &[]);
    w.says(&[(1, "1337", 9.7), (2, "1337", 9.6)]);
    assert_eq!(w.chart(), [row(1, "1337", None), row(2, "1337", None)]);
}

#[test]
fn csdbs_number_decides_before_any_name() {
    let w = World::new(&[("CSDB-demos-year", "2024/A/Mojo", "Mojo", "A"), (DEMOS, "B/B/Layers", "Layers", "B"), (TOP, "007. Layers", "Layers", ""), (DEMOS, "C/C/Nine", "Nine", "C")], &[entry("CSDB-demos-year", "2024/A/Mojo", 50, "Mojo", "A", 2024)]);
    // Number 50 goes by another name on the server, and number 51 is another demo with its name.
    w.says(&[(50, "Mojo final", 9.7), (51, "Mojo", 9.6), (52, "Layers", 9.5), (53, "Nine", 9.4)]);
    assert_eq!(w.chart(), [row(1, "Mojo final", Some("A")), row(2, "Mojo", None), row(3, "Layers", Some("B")), row(4, "Nine", Some("C"))]);
    // The library didn't know the number of that one. Now it does, and finds it by that.
    let k = w.keeper();
    let number = |n: usize| known_number(&k.store, &Listed::load(&k.store, Chart::Demos).places[n].release.clone().unwrap().key);
    // Only the name says that the last is the same one, which isn't enough to keep.
    assert_eq!((number(2), number(3)), (Some(52), None));
    w.says(&[(52, "Renamed", 9.5)]);
    assert_eq!(w.chart(), [row(1, "Renamed", Some("B"))]);
}

#[test]
fn one_whose_folder_is_empty_is_fetched_instead() {
    let w = World::new(&[(DEMOS, "B/B/Layers", "Layers", "B")], &[]);
    std::fs::remove_file(w.at("lib/CSDB-demos/B/B/Layers/a.d64")).unwrap();
    w.says(&[(52, "Layers", 9.5)]);
    // Looking in every folder takes a while on a slow drive, so the chart comes first.
    let (ask, asks) = std::sync::mpsc::channel();
    let (tell, news) = std::sync::mpsc::channel();
    ask.send(Ask::Chart(Chart::Demos)).unwrap();
    let k = w.keeper();
    let t = std::thread::spawn(move || k.run(asks, move |n| if matches!(n, News::Chart { .. }) { let _ = tell.send(n); }));
    for _ in 0..2 { news.recv_timeout(Duration::from_secs(5)).expect("the chart, and then which are empty"); }
    drop(ask);
    t.join().unwrap();
    assert_eq!(seen(&w.keeper().store), [row(1, "Layers", None)]);
}

/// The disk is made from an update that brought one demo.
fn with_update(k: &Keeper<Server>) {
    let today = crate::capture::day(std::time::SystemTime::now());
    let e = entry("CSDB-demos-year", "2026/G/New", 900, "New", "G", today[..4].parse().unwrap());
    k.store.add(&crate::capture::Captured { version: "5.1.2".into(), collection: "CSDB-demos-year".into(), seen: today, entries: vec![e] }).unwrap();
}
fn from_chart(k: &mut Keeper<Server>) -> Option<(String, String)> {
    k.make("5.1.2").unwrap();
    let d: Disc = k.store.get("disc", "5.1.2").unwrap();
    let p = d.picks.iter().find(|p| d.extra.iter().any(|r| r.key == p.key))?;
    Some((d.extra[0].name.clone(), p.reason.clone()))
}

#[test]
fn a_mixed_disk_has_one_from_the_charts_and_none_twice_until_all_have_been() {
    let w = World::new(&[("CSDB-demos-year", "2026/G/New", "New", "G"), (TOP, "001. A", "A", ""), (TOP, "002. B", "B", ""), (TOP, "003. C", "C", "")], &[]);
    std::fs::remove_file(w.at("lib/CSDB-demos-top200/003. C/a.d64")).unwrap();
    let mut k = w.keeper();
    with_update(&k);
    let mut had: Vec<String> = vec![];
    for _ in 0..6 {
        let (name, why) = from_chart(&mut k).unwrap();
        assert_eq!(why, format!("No. {} in CSDb's demo chart", if name == "A" { 1 } else { 2 }));
        had.push(name);
    }
    // C has no files. The other two take turns.
    for two in had.chunks(2) { assert_eq!(two.iter().collect::<HashSet<_>>().len(), 2, "{had:?}") }
    assert!(w.server.asked.lock().unwrap().is_empty(), "making a disk asks for no chart");
    assert_eq!(k.store.get::<Disc>("disc", "5.1.2").unwrap().picks.len(), 2);
}

#[test]
fn a_disk_is_made_without_charts_and_old_ones_still_open() {
    let w = World::new(&[("CSDB-demos-year", "2026/G/New", "New", "G")], &[]);
    let mut k = w.keeper();
    with_update(&k);
    assert_eq!(from_chart(&mut k), None);
    assert_eq!(k.store.get::<Disc>("disc", "5.1.2").unwrap().picks.len(), 1);
    let old: Disc = serde_json::from_str(r#"{"picks":[{"key":"900","reason":"Wildcard"}],"seen":["900"]}"#).unwrap();
    assert_eq!((old.picks.len(), old.extra.len()), (1, 0));
}

#[test]
fn a_chart_from_the_folders_turns_up_once_the_library_has_been_read() {
    let w = World::new(&[], &[]);
    std::fs::remove_file(w.at("Data/library.db")).unwrap();
    assert!(w.keeper().check_chart(Chart::Demos, true).is_err());
    w.read(TOP, &[("001. A", "A")]);
    w.look_again(1);
    assert_eq!(seen(&w.keeper().store), [row(1, "A", Some(""))]);
}

#[test]
fn a_disk_finds_its_pick_after_the_chart_folder_is_renumbered() {
    let w = World::new(&[("CSDB-demos-year", "2026/G/New", "New", "G"), (TOP, "006. Layers", "Layers", "")], &[]);
    let mut k = w.keeper();
    with_update(&k);
    from_chart(&mut k).unwrap();
    crate::shelf::star_mixed(&k.store, "5.1.2").unwrap();
    std::fs::rename(w.at("lib/CSDB-demos-top200/006. Layers"), w.at("lib/CSDB-demos-top200/007. Layers")).unwrap();
    w.read(TOP, &[("007. Layers", "Layers")]);
    w.look_again(1);
    let kept = k.store.all::<crate::shelf::Kept>("starred disc").remove(0).1.disc;
    for d in [k.store.get::<Disc>("disc", "5.1.2").unwrap(), kept] { assert!(!k.library.as_ref().unwrap().files(&d.extra[0]).is_empty(), "{:?}", d.extra) }
}
