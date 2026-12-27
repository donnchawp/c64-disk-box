use super::{sid, touch};
use crate::{dates::*, index::Index, indexer::*, library::Library, store::Store};
use std::{fs, path::PathBuf, sync::{atomic::Ordering::SeqCst, Arc}};

struct World { dir: tempfile::TempDir, shared: Arc<Shared> }
impl World {
    fn new() -> World {
        let w = World { dir: tempfile::tempdir().unwrap(), shared: Arc::default() };
        for d in ["lib/.db", "lib/Games", "lib/Tunes", "lib/Music"] { fs::create_dir_all(w.at(d)).unwrap() }
        for c in ["CSDB-games", "HVSC-games", "HVSC-musicians"] { w.install(c, "1") }
        w.shared.settled.store(true, SeqCst);
        w
    }
    fn at(&self, p: &str) -> PathBuf { self.dir.path().join(p) }
    fn install(&self, c: &str, version: &str) { fs::write(self.at("lib/.db").join(format!("{c}_db.json")), format!(r#"["{version}"]"#)).unwrap() }
    fn game(&self, name: &str, group: &str) { touch(&self.at("lib/Games"), &format!("X/XAAA - XZZZ/{name}/{group}/{name}/a.d64")) }
    fn tune(&self, by: &str, file: &str, title: &str, released: &str) {
        let f = self.at("lib/Music").join(by).join(format!("{file}.sid"));
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, sid(title, released)).unwrap()
    }
    fn library(&self) -> Library { Library { root: self.at("lib"), folders: [("CSDB-games", "Games"), ("HVSC-games", "Tunes"), ("HVSC-musicians", "Music")].map(|(a, b)| (a.to_string(), b.to_string())).into() } }
    fn refresh(&self) {
        Store::open(&self.at("disks.db")).unwrap();
        Reader { db: self.at("disks.db"), library: Some(self.library()), file: self.at("library.db"), shared: self.shared.clone() }.refresh(&|_| {}).unwrap()
    }
    fn index(&self) -> Index { Index::open(&self.at("library.db")).unwrap() }
    fn year(&self, game: &str) -> Option<i32> { self.index().year_of(game) }
}

#[test]
fn a_tune_says_when_it_came_out() {
    let year = |released: &str| read_tune(&sid("Commando", released)).unwrap().year;
    let t = read_tune(&sid("Commando", "1985 Elite")).unwrap();
    assert_eq!((t.title.as_str(), t.year, t.maker.as_str()), ("Commando", Some(1985), "Elite"));
    assert_eq!(read_tune(&sid("Commando", "2008 <?>")).unwrap().maker, "");
    for unsure in ["1993-94 Jammer", "199? Samar", "19?? <?>", ""] { assert_eq!(year(unsure), None, "{unsure}") }
    assert_eq!(read_tune(b"not a tune"), None);
}

#[test]
fn a_game_takes_the_year_of_its_earliest_tune() {
    let w = World::new();
    for g in ["Commando +3", "Last Ninja", "Unheard"] { w.game(g, "Triad") }
    w.tune("C/Cadaver", "Commando", "Commando", "1999 Cadaver");
    w.tune("H/Hubbard_Rob", "Commando", "Commando", "1985 Elite");
    w.tune("D/Daglish_Ben", "Last_Ninja", "The Last Ninja", "1987 System 3");
    w.refresh();
    assert_eq!(["Commando +3", "Last Ninja", "Unheard"].map(|g| w.year(g)), [Some(1985), Some(1987), None]);
}

#[test]
fn a_game_with_many_versions_is_not_given_a_recent_year() {
    let w = World::new();
    w.tune("R/Remix", "Infiltrator", "Infiltrator", "2015 Somebody");
    for n in 0..15 { w.game("Infiltrator", &format!("Group{n}")) }
    w.refresh();
    assert_eq!(w.year("Infiltrator"), Some(2015));
    w.game("Infiltrator", "One More");
    w.install("CSDB-games", "2");
    w.refresh();
    assert_eq!(w.year("Infiltrator"), None);
}

#[test]
fn only_new_tunes_are_read_again() {
    let w = World::new();
    w.game("Commando", "Triad");
    w.tune("H/Hubbard_Rob", "Commando", "Commando", "1985 Elite");
    w.tune("T/Tel_Jeroen", "Cybernoid", "Cybernoid", "1988 Hewson");
    w.refresh();
    w.tune("H/Hubbard_Rob", "Commando", "Commando", "1986 Elite");
    w.game("Cybernoid", "Triad");
    w.install("CSDB-games", "2");
    w.refresh();
    assert_eq!([w.year("Commando"), w.year("Cybernoid")], [Some(1985), Some(1988)]);
    // A new edition of the music may say something else.
    w.install("HVSC-musicians", "2");
    w.refresh();
    assert_eq!(w.year("Commando"), Some(1986));
}

#[test]
fn games_are_dated_later_if_the_drive_goes() {
    let w = World::new();
    w.game("Commando", "Triad");
    w.tune("C/Cadaver", "Commando", "Commando", "1999 Cadaver");
    w.tune("H/Hubbard_Rob", "Commando", "Commando", "1985 Elite");
    let (i, lib) = (w.index(), w.library());
    for c in lib.folders.keys() { i.replace(c, "1", &crate::folders::read(&lib, c, &|| false).unwrap()).unwrap() }
    i.combine(&[]).unwrap();
    // It goes as soon as dating starts.
    let gone = date_games(&i, &lib, &|| { let _ = fs::rename(w.at("lib"), w.at("away")); false });
    assert!(gone.is_err());
    assert_eq!(w.year("Commando"), None);
    fs::rename(w.at("away"), w.at("lib")).unwrap();
    w.refresh();
    assert_eq!(w.year("Commando"), Some(1985));
}
