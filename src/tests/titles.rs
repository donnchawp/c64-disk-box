use super::touch;
use crate::{folders, index::{Index, Query}, library::Library, model::Release, titles::*};
use std::{fs, path::PathBuf};

const FOLDERS: [(&str, &str); 5] = [("CSDB-demos", "Demos"), ("CSDB-demos-year", "Years"), ("CSDB-music", "Music"), ("CSDB-demos-year-party-group", "Party"), ("CSDB-music-year-party-group", "Tunes")];
struct World { dir: tempfile::TempDir, lib: Library }
impl World {
    /// A library with these files: where each is, and what is in it.
    fn new(files: &[(&str, &str)]) -> World {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library { root: dir.path().join("lib"), folders: FOLDERS.map(|(a, b)| (a.to_string(), b.to_string())).into() };
        for f in FOLDERS { fs::create_dir_all(lib.root.join(f.1)).unwrap() }
        let w = World { dir, lib };
        for (f, holds) in files { w.write(f, holds) }
        w.read();
        w
    }
    fn write(&self, f: &str, holds: &str) { touch(&self.lib.root, f); fs::write(self.lib.root.join(f), holds).unwrap() }
    fn file(&self) -> PathBuf { self.dir.path().join("library.db") }
    fn read(&self) {
        let i = Index::open(&self.file()).unwrap();
        for (c, _) in FOLDERS { i.replace(c, "1", &folders::read(&self.lib, c, &|| false).unwrap()).unwrap() }
        i.combine(&[]).unwrap();
        i.set_note("combined", "yes").unwrap();
    }
    /// The entry that has no title, and what it turns out to be.
    fn title(&self) -> Option<Release> {
        let i = Index::open(&self.file()).unwrap();
        let year = i.look(&Query::Year(0)).unwrap().competitions.remove(0);
        let e = crate::party::entrants(year.year, &year.name, None, &[], None, &self.lib).remove(0).1.remove(0);
        title_of(&i, &self.lib, &e.release, None, &|| false)
    }
}

#[test]
fn an_entry_becomes_the_release_that_holds_the_same_files() {
    let w = World::new(&[
        ("Party/2026/Zoo 2026/C64 Demo/01. Light/a.d64", "demo"),
        ("Years/2026/Light/Dream/a.d64", "demo"), ("Years/2026/Light/Dream/readme.txt", "hello"),
        ("Years/2026/Light/Other/a.d64", "else"),
    ]);
    let r = w.title().unwrap();
    assert_eq!((r.name.as_str(), r.group.as_str(), r.year), ("Dream", "Light", 2026));
    // It is the one a search finds, so stars and saves are shared.
    let found = Index::open(&w.file()).unwrap().look(&Query::Text { text: "dream".into(), kind: None }).unwrap();
    assert_eq!(found.items[0].release.key, r.key);
    // Music folders don't name the group, so the entry supplies it. Demos may only be in the collection without years.
    let w = World::new(&[("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune"), ("Music/D/Dance/A.SID", "tune")]);
    let r = w.title().unwrap();
    assert_eq!((r.name.as_str(), r.group.as_str()), ("Dance", "Light"));
    let w = World::new(&[("Party/2026/Zoo 2026/C64 Demo/01. Light/a.d64", "demo"), ("Demos/L/Light/Late/a.d64", "demo")]);
    assert_eq!(w.title().unwrap().name, "Late");
}

#[test]
fn an_entry_never_gets_the_title_of_something_else() {
    let entry = ("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune");
    // The same file name, but another tune, even one of the same length.
    assert_eq!(World::new(&[entry, ("Music/D/Dance/a.sid", "song"), ("Music/L/Long/a.sid", "longer")]).title(), None);
    // The same tune under two titles, so either could be right.
    assert_eq!(World::new(&[entry, ("Music/D/Dance/a.sid", "tune"), ("Music/S/Sing/a.sid", "tune")]).title(), None);
    // Two copies that agree are no problem.
    assert_eq!(World::new(&[entry, ("Music/D/Dance/a.sid", "tune"), ("Music/D/Dance!/a.sid", "tune")]).title().unwrap().name, "Dance");
}

#[test]
fn titles_are_remembered_until_the_library_changes() {
    let w = World::new(&[("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune"), ("Music/D/Dance/a.sid", "tune")]);
    assert_eq!(w.title().unwrap().name, "Dance");
    // Nothing is read again, so a change nobody announced isn't noticed.
    w.write("Music/D/Dance/a.sid", "else");
    assert_eq!(w.title().unwrap().name, "Dance");
    w.write("Music/N/New/a.sid", "tune");
    // Only the music is read again, and not the competition's own folder.
    let i = Index::open(&w.file()).unwrap();
    i.replace("CSDB-music", "2", &folders::read(&w.lib, "CSDB-music", &|| false).unwrap()).unwrap();
    i.combine(&[]).unwrap();
    assert_eq!(w.title().unwrap().name, "New");
}

#[test]
fn contents_beat_a_guess_from_the_place() {
    let w = World::new(&[("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune"), ("Music/L/Logo/a.sid", "tune"), ("Music/G/Go/b.sid", "else")]);
    let i = Index::open(&w.file()).unwrap();
    i.combine(&[super::entry("CSDB-music", "L/Logo", 222, "Logo", "Light", 2026), super::entry("CSDB-music", "G/Go", 111, "Go", "Light", 2026)]).unwrap();
    let mut e = crate::party::entrants(2026, "Zoo 2026", None, &[], None, &w.lib).remove(0).1.remove(0).release;
    // CSDb's results only gave the place, whether or not the library has what they say.
    for guess in [111, 112] {
        (e.id, e.key, e.name) = (Some(guess), guess.to_string(), "Go".into());
        let r = title_of(&i, &w.lib, &e, None, &|| false).unwrap();
        assert_eq!((r.id, r.name.as_str()), (Some(222), "Logo"));
    }
}

#[test]
fn titles_are_only_remembered_from_a_whole_library() {
    let files = [("Party/2026/Zoo 2026/C64 Demo/01. Light/a.d64", "demo"), ("Demos/L/Light/Late/a.d64", "demo")];
    let remembers = |w: &World| {
        assert_eq!(w.title().unwrap().name, "Late");
        w.write(files[1].0, "else");
        w.title().is_some()
    };
    let w = World::new(&files);
    Index::open(&w.file()).unwrap().set_note("combined", "no").unwrap();
    assert!(!remembers(&w), "still being read");
    // Assembly64 also lists collections that were never downloaded. There is nothing to wait for there.
    let w = World::new(&files);
    fs::remove_dir_all(w.lib.root.join("Years")).unwrap();
    Index::open(&w.file()).unwrap().forget("CSDB-demos-year").unwrap();
    assert!(remembers(&w), "a collection isn't installed");
}

#[test]
fn a_new_search_for_titles_ends_the_one_before() {
    let w = World::new(&[("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune"), ("Music/D/Dance/a.sid", "tune")]);
    let entries: Vec<Release> = crate::party::entrants(2026, "Zoo 2026", None, &[], None, &w.lib).into_iter().flat_map(|c| c.1).map(|e| e.release).collect();
    let (send, jobs) = std::sync::mpsc::channel();
    for number in [1, 2] { send.send(Job { number, index: w.file(), library: w.lib.clone(), entries: entries.clone(), event: None }).unwrap() }
    let (tell, told) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || run(jobs, move |n, _| { let _ = tell.send(n); }));
    assert_eq!(told.recv_timeout(std::time::Duration::from_secs(5)), Ok(2));
    drop(send);
    t.join().unwrap();
    assert_eq!(told.try_iter().count(), 0);
}

#[test]
fn csdbs_results_are_matched_by_title_before_place() {
    let w = World::new(&[("Tunes/2026/Zoo 2026/C64 Music/01. Light/a.sid", "tune"), ("Music/D/Dance/a.sid", "tune")]);
    let i = Index::open(&w.file()).unwrap();
    let mut e = crate::party::entrants(2026, "Zoo 2026", None, &[], None, &w.lib).remove(0).1.remove(0).release;
    let result = |id, name: &str, place| crate::csdb::EventEntry { id, name: name.into(), compo: "C64 Music".into(), place, image_url: None };
    let event = |entries| crate::csdb::Event { id: 7, name: "Zoo 2026".into(), date: None, entries };
    let title = |e: &Release, all| title_of(&i, &w.lib, e, Some(&event(all)), &|| false).map(|r| (r.name, r.id)).unwrap();
    // Two shared first place, so only the title can tell.
    assert_eq!(title(&e, vec![result(70, "Other", 1), result(71, "DANCE!", 1)]), ("DANCE!".into(), Some(71)));
    // It is no help if two have that title.
    assert_eq!(title(&e, vec![result(70, "Dance", 1), result(71, "Dance", 1)]), ("Dance".into(), None));
    // The place suggested something else.
    (e.id, e.key, e.name) = (Some(70), "70".into(), "Other".into());
    assert_eq!(title(&e, vec![result(70, "Other", 1), result(71, "Dance", 2)]), ("Dance".into(), Some(71)));
}
