use super::{entry, touch};
use crate::{library::*, model::merge};
use std::{fs, time::{Duration, SystemTime}};

fn lib(root: &std::path::Path) -> Library {
    let f = [("CSDB-games", "Games/CSDB/All"), ("CSDB-demos-year", "Demos/CSDB/Year")];
    Library { root: root.into(), folders: f.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
}
fn names(l: &Library, r: &crate::model::Release) -> Vec<String> {
    l.files(r).iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
fn library_is_found_through_assembly64s_own_settings() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join(".assembly64/db")).unwrap();
    fs::create_dir_all(d.path().join(".assembly64/persistent")).unwrap();
    // base64 of "/tmp/lib/"
    fs::write(d.path().join(".assembly64/db/worklocations_new.json"), r#"[{"encodedPath":"L3RtcC9saWIv","name":""}]"#).unwrap();
    fs::write(d.path().join(".assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games/CSDB/All"},{"name":null,"absoluteInstallationPath":"Private/null"}]"#).unwrap();
    let l = Library::detect(d.path()).unwrap();
    assert_eq!(l.root, std::path::Path::new("/tmp/lib/"));
    assert_eq!(l.folders["CSDB-games"], "Games/CSDB/All");
}

#[test]
fn game_is_found_inside_its_range_folder() {
    let d = tempfile::tempdir().unwrap();
    let l = lib(d.path());
    for (title, folder) in [("1942 +", "0-9/211A - 4THA"), ("Bomb Jack", "B/BOMB - BOOM"), ("Älva", "_Other/_Other")] {
        touch(d.path(), &format!("Games/CSDB/All/{folder}/{title}/FCS/game.d64"));
        let r = merge(vec![entry("CSDB-games", &format!("{title}/FCS"), 1, title, "FCS", 2026)]).remove(0);
        assert_eq!(names(&l, &r), ["game.d64"], "{title}");
    }
}

#[test]
fn release_with_an_empty_folder_has_no_files() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("Demos/CSDB/Year/2026/A/X")).unwrap();
    let r = merge(vec![entry("CSDB-demos-year", "2026/A/X", 1, "X", "A", 2026)]).remove(0);
    assert!(lib(d.path()).files(&r).is_empty());
}

#[test]
fn a_list_cannot_point_outside_the_library() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), "secret/x.prg");
    fs::create_dir_all(d.path().join("lib/Demos/CSDB/Year")).unwrap();
    let r = merge(vec![entry("CSDB-demos-year", "../../../../secret", 1, "X", "A", 2026)]).remove(0);
    assert!(lib(&d.path().join("lib")).files(&r).is_empty());
}

#[test]
fn missing_drive_is_reported() {
    assert!(!lib(std::path::Path::new("/no/such/drive")).connected());
}

#[test]
fn best_file_comes_first() {
    let d = tempfile::tempdir().unwrap();
    for f in ["pipes.sid", "pipes.d64", "pipes_100percent.d64", "readme.txt", ".hidden.d64"] { touch(d.path(), &format!("Demos/CSDB/Year/2026/DC/P/{f}")) }
    let r = merge(vec![entry("CSDB-demos-year", "2026/DC/P", 1, "P", "DC", 2026)]).remove(0);
    assert_eq!(names(&lib(d.path()), &r), ["pipes_100percent.d64", "pipes.d64", "pipes.sid"]);
}

#[test]
fn stale_library_list_is_not_used() {
    let d = tempfile::tempdir().unwrap();
    let list = d.path().join("Demos/CSDB/Year/.releaselog.json");
    touch(d.path(), "Demos/CSDB/Year/.releaselog.json");
    fs::write(&list, r#"[{"name":"X","group":"A","year":"2026","path":"2026/A/X","id":"1"}]"#).unwrap();
    touch(d.path(), ".db/CSDB-demos-year_db.json");
    fs::write(d.path().join(".db/CSDB-demos-year_db.json"), r#"[ "5.1.2" ]"#).unwrap();
    let c = lib(d.path()).list_from_library("CSDB-demos-year").unwrap();
    assert_eq!((c.version.as_str(), c.entries.len()), ("5.1.2", 1));
    let june = SystemTime::now() - Duration::from_secs(180 * 86400);
    fs::File::options().write(true).open(&list).unwrap().set_modified(june).unwrap();
    assert!(lib(d.path()).list_from_library("CSDB-demos-year").is_none());
}

#[test]
fn new_games_are_found_by_comparing_with_last_time() {
    let snap = |t: &[&str]| Snapshot::from([("B/BOMB - BOOM".to_string(), t.iter().map(|s| s.to_string()).collect())]);
    assert_eq!(new_titles(&snap(&["Bomb Jack"]), &snap(&["Bomb Jack", "Bomber"])), [("B/BOMB - BOOM".to_string(), "Bomber".to_string())]);
}

#[test]
fn a_tune_plays_its_sid_before_its_program() {
    let d = tempfile::tempdir().unwrap();
    let lib = Library { root: d.path().into(), folders: [("CSDB-music-year".to_string(), "Music".to_string())].into() };
    for f in ["a.prg", "a.sid"] { touch(d.path(), &format!("Music/2026/G/T/{f}")) }
    let r = merge(vec![entry("CSDB-music-year", "2026/G/T", 1, "T", "G", 2026)]).remove(0);
    assert!(lib.files(&r)[0].ends_with("a.sid"));
}

#[test]
fn renaming_a_range_folder_does_not_make_its_games_new() {
    let old = Snapshot::from([("B/BOMB - BOOM".to_string(), vec!["Bomb Jack".to_string()])]);
    let new = Snapshot::from([("B/BOMB - BOOP".to_string(), vec!["Bomb Jack".to_string(), "Boop".to_string()])]);
    assert_eq!(new_titles(&old, &new), [("B/BOMB - BOOP".to_string(), "Boop".to_string())]);
}

#[test]
fn the_format_is_that_of_the_file_that_runs_first() {
    let d = tempfile::tempdir().unwrap();
    let l = lib(d.path());
    let r = merge(vec![entry("CSDB-demos-year", "2026/G/Let it Go", 1, "Let it Go", "G", 2026)]).remove(0);
    let at = |f: &str| { touch(d.path(), &format!("Demos/CSDB/Year/2026/G/Let it Go/{f}")); l.format(&r) };
    assert_eq!(l.format(&r), "");
    assert_eq!(at("a.CRT"), "CRT");
    assert_eq!(at("a.reu"), "CRT", "a cartridge can't use a memory image");
    // Disks that belong together run before anything else.
    at("let_it_go_side1.g64");
    assert_eq!(at("let_it_go_side2.g64"), "G64 + REU");
}

#[test]
fn memory_images_are_not_programs_and_the_likeliest_comes_first() {
    let d = tempfile::tempdir().unwrap();
    let l = lib(d.path());
    let r = merge(vec![entry("CSDB-demos-year", "2026/G/Let it Go", 1, "Let it Go", "G", 2026)]).remove(0);
    let at = |f: &str| touch(d.path(), &format!("Demos/CSDB/Year/2026/G/Let it Go/{f}"));
    at("a_sid.reu");
    at("let_it_go.REU");
    assert!(names(&l, &r).is_empty());
    at("Extra/let_it_go.reu");
    at("let_it_go.prg");
    let files = l.files(&r);
    assert_eq!(names(&l, &r), ["let_it_go.prg"]);
    let images: Vec<String> = l.memory(&r, files.first().map(|f| f.as_path())).iter().map(|f| f.strip_prefix(d.path().join("Demos/CSDB/Year/2026/G/Let it Go")).unwrap().display().to_string()).collect();
    assert_eq!(images, ["let_it_go.REU", "a_sid.reu", &*["Extra", "let_it_go.reu"].join(std::path::MAIN_SEPARATOR_STR)]);
}
