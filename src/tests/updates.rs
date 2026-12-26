use super::entry;
use crate::{capture::read_zip, model::*};
use std::{fs, io::Write};

const LIST: &str = r#"[{"name":"Carmilla","group":"VCC","year":"2026","path":"2026/VCC/Carmilla","id":"266344","type":"csdb","category":1},
 {"name":"zj","year":"19??","path":"2026/zj","id":"","type":"csdb","category":1}]"#;

fn zip_with(dir: &std::path::Path, file: &str, inside: &str, text: &str) -> std::path::PathBuf {
    let p = dir.join(file);
    let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
    z.start_file(inside, zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(text.as_bytes()).unwrap();
    z.finish().unwrap();
    p
}

#[test]
fn list_in_a_zip_becomes_entries() {
    let d = tempfile::tempdir().unwrap();
    let c = read_zip(&zip_with(d.path(), "CSDB-demos-year_5.1.2-5.1.1_delta.zip", "Year/.releaselog.json", LIST)).unwrap().unwrap();
    assert_eq!((c.version.as_str(), c.collection.as_str()), ("5.1.2", "CSDB-demos-year"));
    assert_eq!(c.entries[0], entry("CSDB-demos-year", "2026/VCC/Carmilla", 266344, "Carmilla", "VCC", 2026));
    // Some releases have no group, id or proper year.
    assert_eq!((c.entries[1].group.as_str(), c.entries[1].id, c.entries[1].year), ("", None, 0));
}

#[test]
fn zip_without_a_list_is_ignored() {
    let d = tempfile::tempdir().unwrap();
    assert!(read_zip(&zip_with(d.path(), "HVSC-games_5.1.2.zip", "Games/a.sid", "x")).unwrap().is_none());
}

#[test]
fn half_written_zip_is_an_error_not_a_crash() {
    let d = tempfile::tempdir().unwrap();
    let whole = fs::read(zip_with(d.path(), "CSDB-games_5.1.2-5.1.1_delta.zip", "All/.releaselog.json", LIST)).unwrap();
    let p = d.path().join("CSDB-games_5.1.3-5.1.2_delta.zip");
    fs::write(&p, &whole[..whole.len() / 2]).unwrap();
    assert!(read_zip(&p).is_err());
}

#[test]
fn same_release_in_several_lists_is_one_release() {
    let r = merge(vec![
        entry("CSDB-music-year-party-group", "2026/P/C64 Music/01. A", 7, "Tune", "A", 2026),
        entry("CSDB-demos-year", "2026/A/Demo", 5, "Demo", "A", 2026),
        entry("CSDB-demos-onefile", "A/A/Demo", 5, "Demo", "A", 2026),
    ]);
    assert_eq!(r.len(), 2);
    let demo = r.iter().find(|r| r.id == Some(5)).unwrap();
    assert_eq!((demo.kind, demo.entries.len()), (Kind::Demo, 2));
    assert_eq!(r.iter().find(|r| r.id == Some(7)).unwrap().kind, Kind::Music);
}

#[test]
fn rating_and_competition_come_from_the_folder_path() {
    let one = |c: &str, p: &str| merge(vec![entry(c, p, 1, "X", "G", 2026)]).remove(0);
    assert_eq!(one("CSDB-demos-rating-year-group", "9/2026/Dual Crew/X").rating_hint(), Some(9));
    assert_eq!(one("CSDB-demos-year", "2026/Dual Crew/X").rating_hint(), None);
    let p = one("CSDB-demos-year-party-group", "2026/Transmission64 2026/C64 Demo/01. Dual Crew").party().unwrap();
    assert_eq!(p, Party { name: "Transmission64 2026".into(), compo: "C64 Demo".into(), place: 1 });
    assert_eq!(one("CSDB-demos-year-party-group", "2026/T/Outside compo/IceX").party().unwrap().place, 0);
}
