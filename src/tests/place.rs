use super::touch;
use crate::{index::Index, place::*, store::Store};
use std::{fs, path::Path};

fn fill(p: &Place) -> Store {
    let s = Store::open(&p.db()).unwrap();
    s.put("starred release", "5", &"Bomb Jack").unwrap();
    touch(&p.0, "Pictures/5.png");
    touch(&p.0, "Saves/Bomb Jack/side1.d64");
    touch(&p.0, "Downloads/1/7/a.d64");
    s
}
fn intact(p: &Place) -> bool {
    Store::open(&p.db()).unwrap().get::<String>("starred release", "5").as_deref() == Some("Bomb Jack") && p.pictures().join("5.png").is_file() && p.saves().join("Bomb Jack/side1.d64").is_file() && p.downloads().join("1/7/a.d64").is_file()
}

#[test]
fn everything_is_in_documents_unless_another_folder_was_chosen() {
    let d = tempfile::tempdir().unwrap();
    let first = find(d.path()).unwrap();
    assert_eq!(first.0, d.path().join("Documents/C64 Disk Box"));
    for p in [first.db(), first.pictures(), first.saves(), first.vice()] { assert!(p.starts_with(&first.0) && p != first.0) }
    let other = Place(d.path().join("Other"));
    fs::create_dir_all(&other.0).unwrap();
    remember(d.path(), &other).unwrap();
    assert_eq!(find(d.path()).unwrap(), other);
    // On a drive that isn't connected: say so instead of starting again with nothing.
    fs::remove_dir(&other.0).unwrap();
    assert!(find(d.path()).is_err());
    remember(d.path(), &first).unwrap();
    assert_eq!(find(d.path()).unwrap(), first);
}

#[test]
fn data_from_the_first_version_is_moved_out_of_the_library_folder() {
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (d.path().join("Library/c64-disks"), Place(d.path().join("Documents/C64 Disk Box")));
    let s = Store::open(&old.join("discs.db")).unwrap();
    s.put("starred release", "5", &"Bomb Jack").unwrap();
    for f in ["pictures/5.png", "disks/5/Shadow/side1.d64", "vice/standard.ini"] { touch(&old, f) }
    drop(s);
    adopt(&old, &new).unwrap();
    assert_eq!(Store::open(&new.db()).unwrap().get::<String>("starred release", "5").unwrap(), "Bomb Jack");
    assert!(new.pictures().join("5.png").is_file());
    assert!(new.saves().join("From the first version/5/Shadow/side1.d64").is_file());
    assert!(!old.exists());
    // Never over the top of what is already there.
    Store::open(&old.join("discs.db")).unwrap();
    adopt(&old, &new).unwrap();
    assert!(old.join("discs.db").is_file() && Store::open(&new.db()).unwrap().has("starred release", "5"));
}

#[test]
fn a_move_that_fails_leaves_the_old_folder_as_it_was() {
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (Place(d.path().join("Old")), Place(d.path().join("New")));
    let s = fill(&old);
    touch(d.path(), "New/Saves"); // a file where a folder should go
    assert!(copy(&s, &old, &new).is_err());
    assert!(intact(&old) && !new.db().exists() && new.0.join("Saves").is_file());
}

#[test]
fn clearing_the_old_folder_leaves_other_peoples_files() {
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (Place(d.path().join("Old")), Place(d.path().join("New")));
    let s = fill(&old);
    touch(&old.0, "my notes.txt");
    copy(&s, &old, &new).unwrap();
    drop(s);
    clear(&old);
    assert!(intact(&new));
    assert_eq!(fs::read_dir(&old.0).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>(), ["my notes.txt"]);
}

#[test]
fn choosing_a_folder_in_use_makes_one_inside_it() {
    let d = tempfile::tempdir().unwrap();
    let now = Place(d.path().join("Documents/C64 Disk Box"));
    fill(&now);
    let pick = |p: &Path| choose(&now, p).map(|p| p.0).ok();
    fs::create_dir_all(d.path().join("Empty")).unwrap();
    touch(d.path(), "Photos/a.jpg");
    assert_eq!(pick(&d.path().join("Empty")), Some(d.path().join("Empty")));
    assert_eq!(pick(&d.path().join("Photos")), Some(d.path().join("Photos/C64 Disk Box")));
    // Not inside itself, not where it already is, and not over another copy.
    assert_eq!((pick(&now.saves()), pick(&d.path().join("Documents"))), (None, None));
    fill(&Place(d.path().join("Photos/C64 Disk Box")));
    assert_eq!(pick(&d.path().join("Photos")), None);
}

#[test]
fn the_index_moves_too_so_the_library_is_not_read_again() {
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (Place(d.path().join("Old")), Place(d.path().join("New")));
    let s = fill(&old);
    let i = Index::open(&old.index()).unwrap();
    i.replace("CSDB-demos", "5.1.2", &[]).unwrap();
    copy(&s, &old, &new).unwrap();
    assert_eq!(Index::open(&new.index()).unwrap().marks()["CSDB-demos"], "5.1.2");
}
