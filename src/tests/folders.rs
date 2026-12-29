use super::touch;
use crate::{folders::*, library::Library, model::merge};
use std::path::Path;

fn lib(root: &Path, collection: &str) -> Library { Library { root: root.into(), folders: [(collection.to_string(), "Here".to_string())].into() } }
fn read_one(collection: &str, file: &str) -> (Library, Copy, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    touch(&d.path().join("Here"), file);
    let l = lib(d.path(), collection);
    let mut all = read(&l, collection, &|| false).unwrap();
    assert_eq!(all.len(), 1, "{collection}: {all:?}");
    (l, all.remove(0), d)
}

#[test]
fn each_kind_of_collection_gives_the_right_title_group_and_year() {
    for (collection, file, title, group, year) in [
        ("CSDB-demos", "L/Lethal/No Women Allowed/a.d64", "No Women Allowed", "Lethal", 0),
        ("CSDB-demos-year", "2013/Pievspie/Boyt Kikker/a.d64", "Boyt Kikker", "Pievspie", 2013),
        ("CSDB-demos-rating-year-group", "7/2014/Low Spirit/The Chromatic Intro/a.d64", "The Chromatic Intro", "Low Spirit", 2014),
        ("CSDB-demos-onefile-top200", "081. (9.4) Quondam Tunneling/a.sid", "Quondam Tunneling", "", 0),
        ("CSDB-demos-year-top20", "2003/08. We Laser/a.d64", "We Laser", "", 2003),
        // What Assembly64 writes when nobody is named.
        ("CSDB-demos", "_Other/___MISC___/Mindsmear/a.d64", "Mindsmear", "", 0),
        // Each version of a game has its own folder, except when an update put the files straight in.
        ("CSDB-games", "U/UNSP - UUNO/Uridium/The Terminator/Uridium +3/a.d64", "Uridium +3", "The Terminator", 0),
        ("CSDB-games", "U/UNSP - UUNO/Uridium +3/The Terminator/a.d64", "Uridium +3", "The Terminator", 0),
        ("CSDB-games-4k", "K/Kiteee/The 7th Division/a.prg", "Kiteee", "The 7th Division", 0),
        ("GAMEBase-games", "K/KEYB - KLEP/Killer Games/a.d64", "Killer Games", "", 0),
        ("OneLoad64", "crt/J/Jewels of babylon/a.crt", "Jewels of babylon", "", 0),
        ("HVSC-musicians", "H/Hubbard_Rob/Action_Biker/Action_Biker.sid", "Action Biker", "Hubbard Rob", 0),
        ("HVSC-musicians", "H/Hubbard_Rob/Worktunes/Action_Biker/Action_Biker.sid", "Action Biker", "Hubbard Rob", 0),
        ("HVSC-musicians", "0-9/20CC/PCWTune_88.sid/PCW-Tune_88.sid", "PCW-Tune 88", "20CC", 0),
        ("Something-new", "A/Whatever/A Release/a.d64", "A Release", "", 0),
    ] {
        let (_, c, _d) = read_one(collection, file);
        assert_eq!((c.title.as_deref(), c.group.as_deref().unwrap_or(""), c.year), (Some(title), group, year), "{file}");
    }
    // Competitions and intros only say who made it.
    let (_, c, _d) = read_one("CSDB-music-year-party-group", "2002/LCP 2002/C64 Music/03. Dane/a.d64");
    assert_eq!((c.title, c.group.as_deref(), c.year, c.label.as_str()), (None, Some("Dane"), 2002, "LCP 2002, C64 Music, 3rd"));
    let (_, c, _d) = read_one("CSDB-intros", "K/Killer Rats/a.d64");
    assert_eq!((c.title, c.group.as_deref()), (None, Some("Killer Rats")));
}

#[test]
fn everything_read_can_be_found_again_to_run() {
    for (collection, file) in [
        ("CSDB-games", "U/UNSP - UUNO/Uridium/The Terminator/Uridium +3/a.d64"),
        ("GAMEBase-games", "K/KEYB - KLEP/Killer Games/a.d64"),
        // Filed under a letter that isn't its own.
        ("GAMEBase-games", "B/BEAR - BOAT/The Bear/a.d64"),
        ("HVSC-musicians", "H/Hubbard_Rob/Action_Biker/Action_Biker.sid"),
        ("Assembly64-2sid", "J/Joe_2SID.sid"),
    ] {
        let (l, c, d) = read_one(collection, file);
        // A neighbour that must not be mistaken for it.
        touch(&d.path().join("Here"), "J/Another.sid");
        let r = merge(vec![super::entry(collection, &c.path, 1, "x", "y", 0)]).remove(0);
        assert_eq!(l.files(&r), [d.path().join("Here").join(file)], "{file}");
        assert!(l.find(&r).is_some_and(|f| f.is_dir()), "{file}");
    }
}

#[test]
fn games_filed_twice_or_updated_in_place_are_all_reachable() {
    let d = tempfile::tempdir().unwrap();
    // Neighbouring ranges can share a title, and an update can add files beside an older version's folder.
    let files = ["0-9/0AAA - 1942/1942/Zacke/1942/one.d64", "0-9/1942 - 21AA/1942/Zacke/1942/two.d64", "D/DEAD - DEAT/Death Wake/Soft/Death Wake/old.d64", "D/DEAD - DEAT/Death Wake/Soft/new.d64"];
    for f in files { touch(&d.path().join("Here"), f) }
    let l = lib(d.path(), "CSDB-games");
    let mut run: Vec<_> = read(&l, "CSDB-games", &|| false).unwrap().into_iter().map(|c| l.files(&merge(vec![super::entry("CSDB-games", &c.path, 1, "x", "y", 0)])[0])[0].file_name().unwrap().to_string_lossy().into_owned()).collect();
    run.sort();
    assert_eq!(run, ["new.d64", "old.d64", "one.d64", "two.d64"]);
}

#[test]
fn games_for_burning_to_a_chip_are_left_out_as_they_cannot_be_run() {
    let d = tempfile::tempdir().unwrap();
    for f in ["bin/E/Elite/Elite.bin", "crt/E/Elite/Elite.crt", "prg/E/Elite/Elite.prg"] { touch(&d.path().join("Here"), f) }
    let found = read(&lib(d.path(), "OneLoad64"), "OneLoad64", &|| false).unwrap();
    assert_eq!(found.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["crt/E/Elite", "prg/E/Elite"]);
}
