use super::{entry, touch};
use crate::{model::{merge, Release}, place::Place, saves::*, store::Store};
use std::{fs, path::{Path, PathBuf}};

struct Shelf { d: tempfile::TempDir, s: Store, r: Release, p: Place }
impl Shelf {
    fn new() -> Shelf {
        let d = tempfile::tempdir().unwrap();
        for f in ["side1.d64", "side2.d64", "game.prg"] { touch(d.path(), &format!("lib/Bomb/{f}")) }
        let s = Store::open(&d.path().join("t.db")).unwrap();
        Shelf { s, p: Place(d.path().join("Documents")), r: merge(vec![entry("CSDB-games", "Bomb/X", 5, "Bomb: Jack/2 +3D", "Shadow", 2026)]).remove(0), d }
    }
    fn at(&self, p: &str) -> PathBuf { self.d.path().join(p) }
    fn begin(&self) -> Ready { begin(&self.s, &self.p, &self.r, &self.at("lib/Bomb"), &["side1.d64", "side2.d64", "game.prg"].map(|f| self.at("lib/Bomb").join(f))).unwrap() }
    /// Plays once, saving something on the first disk.
    fn play(&self, save: &str) { let g = self.begin(); fs::write(&g.disks[0], save).unwrap(); settle(&self.s, &self.p).unwrap(); }
}
fn read(p: &Path) -> String { fs::read_to_string(p).unwrap() }
fn files(dir: &Path) -> Vec<String> {
    fn walk(d: &Path, root: &Path, out: &mut Vec<String>) { for e in fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, root, out) } else { out.push(p.strip_prefix(root).unwrap().display().to_string().replace('\\', "/")) } } }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn only_a_disk_that_was_written_to_is_kept() {
    let w = Shelf::new();
    let g = w.begin();
    assert!(g.disks[..2].iter().all(|d| d.starts_with(w.p.vice())));
    assert_eq!(g.disks[2], w.at("lib/Bomb/game.prg")); // programs aren't written to
    // Rewriting the same contents isn't a save.
    fs::write(&g.disks[1], "x").unwrap();
    assert_eq!(settle(&w.s, &w.p).unwrap(), 0);
    assert!(!w.p.saves().exists());

    w.play("high score");
    assert_eq!(files(&w.at("Documents/Saves")), ["Bomb_ Jack_2 +3D - Shadow (5)/side1.d64"]);
    assert_eq!(read(&w.at("lib/Bomb/side1.d64")), "x");
    assert!(files(&w.p.vice()).is_empty());
}

#[test]
fn the_next_game_carries_on_from_the_save() {
    let w = Shelf::new();
    w.play("level 2");
    let g = w.begin();
    assert_eq!((read(&g.disks[0]), read(&g.disks[1])), ("level 2".into(), "x".into()));
    fs::write(&g.disks[0], "level 3").unwrap();
    settle(&w.s, &w.p).unwrap();
    assert_eq!(read(&w.begin().disks[0]), "level 3");
    assert_eq!(files(&w.at("Documents/Saves")).len(), 1);
}

#[test]
fn a_new_version_of_a_disk_never_replaces_a_save() {
    let w = Shelf::new();
    w.play("level 2");
    // Downloaded again, but the same: the save still fits.
    fs::write(w.at("lib/Bomb/side1.d64"), "x").unwrap();
    assert!(!w.begin().set_aside);
    for (version, save) in [("version 2", "level 7"), ("version 3", "level 9")] {
        fs::write(w.at("lib/Bomb/side1.d64"), version).unwrap();
        let g = w.begin();
        assert_eq!((g.set_aside, read(&g.disks[0])), (true, version.to_string()));
        fs::write(&g.disks[0], save).unwrap();
        settle(&w.s, &w.p).unwrap();
    }
    let dir = w.at("Documents/Saves/Bomb_ Jack_2 +3D - Shadow (5)");
    let mut all: Vec<_> = files(&dir).iter().map(|f| read(&dir.join(f))).collect();
    all.sort();
    assert_eq!(all, ["level 2", "level 7", "level 9"]);
    assert_eq!(read(&dir.join("side1.d64")), "level 9");
}

#[test]
fn a_save_survives_the_app_closing_early() {
    let w = Shelf::new();
    fs::write(&w.begin().disks[0], "level 2").unwrap();
    let Shelf { d, s, p, .. } = w;
    drop(s);
    let s = Store::open(&d.path().join("t.db")).unwrap();
    assert_eq!(settle(&s, &p).unwrap(), 1);
}

#[test]
fn a_save_waits_when_its_folder_cannot_be_written() {
    let w = Shelf::new();
    fs::write(&w.begin().disks[0], "level 2").unwrap();
    fs::write(w.p.saves(), "a file in the way").unwrap();
    assert!(settle(&w.s, &w.p).is_err());
    fs::remove_file(w.p.saves()).unwrap();
    assert_eq!(settle(&w.s, &w.p).unwrap(), 1);
    assert_eq!(read(&w.begin().disks[0]), "level 2");
}

/// Such as an EasyFlash: its parts are a bank, where it goes, and what is in it.
fn cartridge(name: &str, parts: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut all = b"C64 CARTRIDGE   \0\0\0\x40\x01\0\0\x20\x01\0\0\0\0\0\0\0".to_vec();
    all.extend(name.bytes().chain(std::iter::repeat(0)).take(32));
    for (bank, at, data) in parts {
        all.extend(b"CHIP");
        all.extend((data.len() as u32 + 16).to_be_bytes());
        for n in [2, *bank, *at, data.len() as u16] { all.extend(n.to_be_bytes()) }
        all.extend(data)
    }
    all
}

/// VICE writes the whole cartridge out when it comes out, in its own way, even when the game saved nothing.
#[test]
fn a_cartridge_is_kept_only_if_the_game_saved_on_it() {
    let w = Shelf::new();
    let (lib, k) = (w.at("lib/Bomb/game.crt"), 0x2000);
    let original = cartridge("Bomb Jack", &[(0, 0x8000, [vec![1; k], vec![2; k]].concat()), (1, 0x8000, vec![0xff; k]), (2, 0xe000, vec![3; k])]);
    fs::write(&lib, &original).unwrap();
    let begin = || begin(&w.s, &w.p, &w.r, &w.at("lib/Bomb"), std::slice::from_ref(&lib)).unwrap().disks.remove(0);
    let rewritten = |save: u8| cartridge("EasyFlash", &[(0, 0x8000, vec![1; k]), (0, 0xa000, vec![2; k]), (2, 0xa000, vec![save; k])]);

    fs::write(begin(), rewritten(3)).unwrap();
    assert_eq!(settle(&w.s, &w.p).unwrap(), 0);
    let copy = begin();
    assert!(copy.starts_with(w.p.vice()));
    fs::write(copy, rewritten(4)).unwrap();
    assert_eq!(settle(&w.s, &w.p).unwrap(), 1);
    assert_eq!(fs::read(begin()).unwrap(), rewritten(4));
    assert_eq!(fs::read(&lib).unwrap(), original);
}
