use super::{entry, touch};
use crate::{capture::Captured, index::*, indexer::*, library::Library, model::Release, place::Place, saves, shelf, store::Store};
use std::{cell::RefCell, fs, path::PathBuf, sync::{atomic::Ordering::SeqCst, mpsc::channel, Arc}, time::Duration};

struct World { dir: tempfile::TempDir, shared: Arc<Shared> }
impl World {
    /// A demo and a game, both installed.
    fn new() -> World {
        let w = World { dir: tempfile::tempdir().unwrap(), shared: Arc::default() };
        w.demo("First");
        touch(&w.at("lib"), "Games/B/BAAA - BZZZ/Bubble/Triad/Bubble/a.d64");
        for c in ["CSDB-demos", "CSDB-games"] { w.install(c, "1") }
        w.shared.settled.store(true, SeqCst);
        w
    }
    fn at(&self, p: &str) -> PathBuf { self.dir.path().join(p) }
    fn demo(&self, name: &str) { touch(&self.at("lib"), &format!("Demos/A/Light/{name}/a.d64")) }
    fn install(&self, c: &str, version: &str) { fs::create_dir_all(self.at("lib/.db")).unwrap(); fs::write(self.at("lib/.db").join(format!("{c}_db.json")), format!(r#"["{version}"]"#)).unwrap() }
    fn store(&self) -> Store { Store::open(&self.at("disks.db")).unwrap() }
    fn reader(&self) -> Reader {
        let folders = [("CSDB-demos", "Demos"), ("CSDB-games", "Games")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        Reader { db: self.at("disks.db"), library: Some(Library { root: self.at("lib"), folders }), file: self.at("library.db"), shared: self.shared.clone() }
    }
    /// Refreshes, and says how many collections were read.
    fn refresh(&self, r: &Reader) -> usize {
        let read = RefCell::new(0);
        r.refresh(&|x| if let Report::Reading(Some(_)) = x { *read.borrow_mut() += 1 }).unwrap();
        read.into_inner()
    }
    fn found(&self, text: &str) -> Vec<Release> { Index::look_at(&self.at("library.db")).unwrap().look(&Query::Text { text: text.into(), kind: None }).unwrap().items.into_iter().map(|i| i.release).collect() }
}

#[test]
fn only_collections_that_changed_are_read_again() {
    let w = World::new();
    let r = w.reader();
    assert_eq!(w.refresh(&r), 2);
    assert_eq!((w.found("first").len(), w.found("bubble").len()), (1, 1));
    assert_eq!(w.refresh(&r), 0);
    w.demo("Second");
    fs::remove_dir_all(w.at("lib/Demos/A/Light/First")).unwrap();
    w.install("CSDB-demos", "1.1");
    // Also after the app has been closed.
    assert_eq!(w.refresh(&w.reader()), 1);
    assert_eq!((w.found("first").len(), w.found("second").len(), w.found("bubble").len()), (0, 1, 1));
}

#[test]
fn nothing_is_read_while_assembly64_is_updating() {
    let w = World::new();
    w.shared.settled.store(false, SeqCst);
    let r = w.reader();
    assert_eq!(w.refresh(&r), 0);
    w.shared.settled.store(true, SeqCst);
    // An update that starts halfway stops the reading, and what was half read isn't kept.
    r.refresh(&|x| if let Report::Reading(Some((1, _))) = x { w.shared.settled.store(false, SeqCst) }).unwrap();
    w.shared.settled.store(true, SeqCst);
    assert_eq!(w.refresh(&r), 1);
    assert_eq!((w.found("first").len(), w.found("bubble").len()), (1, 1));
}

#[test]
fn unplugging_the_drive_loses_nothing_but_a_removed_collection_goes() {
    let w = World::new();
    let r = w.reader();
    w.refresh(&r);
    fs::rename(w.at("lib"), w.at("away")).unwrap();
    assert_eq!(w.refresh(&r), 0);
    assert_eq!(w.found("first").len(), 1);
    fs::rename(w.at("away"), w.at("lib")).unwrap();
    assert_eq!(w.refresh(&r), 0);
    fs::remove_dir_all(w.at("lib/Demos")).unwrap();
    w.refresh(&r);
    assert_eq!((w.found("first").len(), w.found("bubble").len()), (0, 1));
}

#[test]
fn a_star_and_a_save_survive_a_csdb_number_turning_up() {
    let w = World::new();
    let (r, s) = (w.reader(), w.store());
    w.refresh(&r);
    let before = w.found("first").remove(0);
    assert_eq!(before.id, None);
    shelf::star_release(&s, &before).unwrap();
    s.put("saved disk", &format!("{}\na.d64", before.key), &"kept").unwrap();
    s.add(&Captured { version: "2".into(), collection: "CSDB-demos".into(), seen: "2026-12-26".into(), entries: vec![entry("CSDB-demos", "A/Light/First", 77, "First", "Light", 1990)] }).unwrap();
    w.refresh(&r);
    let after = w.found("first").remove(0);
    assert_eq!((after.id, after.year), (Some(77), 1990));
    let stars: Vec<Release> = s.all::<Release>(shelf::RELEASES).into_iter().map(|x| x.1).collect();
    assert_eq!(stars.iter().map(|r| (r.key.as_str(), r.id)).collect::<Vec<_>>(), [(after.key.as_str(), Some(77))]);
    assert_eq!(s.get::<String>("saved disk", &format!("{}\na.d64", after.key)).as_deref(), Some("kept"));
}

#[test]
fn only_the_latest_search_is_answered() {
    let w = World::new();
    w.refresh(&w.reader());
    let ((ask, asked), (tell, told)) = (channel(), channel());
    let text = |t: &str| Query::Text { text: t.into(), kind: None };
    for t in ["b", "bu", "bubble"] { ask.send(Search::For(text(t))).unwrap() }
    let (file, shared) = (w.at("library.db"), w.shared.clone());
    std::thread::spawn(move || answer(file, shared, asked, move |r| { let _ = tell.send(r); }));
    let Report::Found(q, f) = told.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("not an answer") };
    assert_eq!((q, f.items.len()), (text("bubble"), 1));
    drop(ask);
    assert!(told.recv_timeout(Duration::from_secs(5)).is_err());
}

#[test]
fn a_save_made_while_the_number_turns_up_is_the_one_used_next() {
    let w = World::new();
    let (r, s, p) = (w.reader(), w.store(), Place(w.at("ours")));
    w.refresh(&r);
    let (dir, disk) = (w.at("lib/Demos/A/Light/First"), w.at("lib/Demos/A/Light/First/a.d64"));
    let play = |r: &Release, save: Option<&str>| {
        let copy = saves::begin(&s, &p, r, &dir, std::slice::from_ref(&disk)).unwrap().disks.remove(0);
        let was = fs::read_to_string(&copy).unwrap();
        if let Some(x) = save { fs::write(copy, x).unwrap() }
        was
    };
    let before = w.found("first").remove(0);
    play(&before, Some("save 1"));
    // Starting it again keeps the first save.
    assert_eq!(play(&before, Some("save 2")), "save 1");
    s.add(&Captured { version: "2".into(), collection: "CSDB-demos".into(), seen: "2026-12-26".into(), entries: vec![entry("CSDB-demos", "A/Light/First", 77, "First", "Light", 1990)] }).unwrap();
    w.refresh(&r);
    saves::settle(&s, &p).unwrap();
    w.refresh(&r);
    assert_eq!(play(&w.found("first")[0], None), "save 2");
}

#[test]
fn searches_notice_when_the_index_is_made_again() {
    let w = World::new();
    w.refresh(&w.reader());
    // As if an older version of the app had made it.
    rusqlite::Connection::open(w.at("library.db")).unwrap().execute_batch("PRAGMA user_version=99").unwrap();
    let ((ask, asked), (tell, told)) = (channel(), channel());
    let (file, shared) = (w.at("library.db"), w.shared.clone());
    std::thread::spawn(move || answer(file, shared, asked, move |r| { let _ = tell.send(r); }));
    let look = |t: &str| {
        ask.send(Search::For(Query::Text { text: t.into(), kind: None })).unwrap();
        let Report::Found(_, f) = told.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("not an answer") };
        f.items.len()
    };
    look("first");
    w.demo("Second");
    w.refresh(&w.reader());
    assert_eq!(look("second"), 1);
}
