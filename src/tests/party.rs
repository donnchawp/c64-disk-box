use super::{entry, touch};
use crate::{csdb::{Event, EventEntry}, library::Library, model::merge, party::{competition, entrants}};

const P: &str = "Transmission64 2026";

fn won(id: u32, name: &str, compo: &str, place: u32) -> EventEntry { EventEntry { id, name: name.into(), compo: compo.into(), place, image_url: None } }

#[test]
fn competition_joins_demos_graphics_and_music_with_real_titles() {
    let d = tempfile::tempdir().unwrap();
    let lib = Library { root: d.path().into(), folders: ["demos", "graphics", "music"].map(|k| (format!("CSDB-{k}-year-party-group"), format!("{k}/Party"))).into() };
    for f in [
        "demos/Party/2026/Transmission64 2026/C64 Demo/02. Camelot/unnamed.d64",
        "demos/Party/2026/Transmission64 2026/C64 Demo/01. Dual Crew/pipes.d64",
        // Two tunes shared second place.
        "music/Party/2026/Transmission64 2026/C64 Music/02. Fairlight/allyoursidbase.prg",
        "music/Party/2026/Transmission64 2026/C64 Music/02. Lethargy/vn-micro_beat.prg",
        "graphics/Party/2026/Transmission64 2026/C64 Graphics/09. Pixel Punx/yikes.prg",
    ] { touch(d.path(), f) }
    let event = Event { id: 3609, name: P.into(), date: None, entries: vec![
        won(1, "Pipes'n'Lines", "C64 Demo", 1), won(2, "Un-named", "C64 Demo", 2), won(9, "Not Downloaded", "C64 Demo", 3),
        won(3, "Micro Beat", "C64 Music", 2), won(4, "All Your SIDbase", "C64 Music", 2),
    ] };
    let new = merge(vec![entry("CSDB-demos-year-party-group", "2026/Transmission64 2026/C64 Demo/01. Dual Crew", 1, "Pipes'n'Lines", "Dual Crew", 2026)]);

    let got: Vec<_> = entrants(2026, P, Some(&event), &new, Some("5.1.2"), &lib).into_iter().map(|(c, e)| (c, e.into_iter().map(|e| (e.place, e.release.name, e.release.group, e.new)).collect::<Vec<_>>())).collect();
    let t = |p, n: &str, g: &str, new| (p, n.to_string(), g.to_string(), new);
    assert_eq!(got, [
        ("C64 Demo".to_string(), vec![t(1, "Pipes'n'Lines", "Dual Crew", true), t(2, "Un-named", "Camelot", false)]),
        ("C64 Graphics".into(), vec![t(9, "Pixel Punx", "Pixel Punx", false)]), // unknown to CSDb: named after its folder
        ("C64 Music".into(), vec![t(2, "All Your SIDbase", "Fairlight", false), t(2, "Micro Beat", "Lethargy", false)]),
    ]);

    // Without CSDb every entry is still there and can still be run.
    let offline = entrants(2026, P, None, &new, Some("5.1.2"), &lib);
    assert_eq!(offline.iter().map(|c| c.1.len()).sum::<usize>(), 5);
    assert!(offline.iter().flat_map(|c| &c.1).all(|e| !lib.files(&e.release).is_empty()));
}

#[test]
fn a_garbled_or_capitalised_copy_is_the_same_competition() {
    assert_eq!(competition(2024, "Fj\u{c3}\u{a4}lldata 2024"), competition(2024, "Fjälldata 2024"));
    assert_eq!(competition(2013, "ZOO 2013"), competition(2013, "Zoo 2013"));
    // What looks a little odd but isn't garbled is left alone.
    assert_ne!(competition(2024, "KozMOS2024"), competition(2024, "KozMOS 2024"));
    assert_ne!(competition(1991, "Bocholt Meeting"), competition(1992, "Bocholt Meeting"));
}

#[test]
fn each_entry_is_shown_once_and_only_from_the_right_year() {
    let d = tempfile::tempdir().unwrap();
    let lib = Library { root: d.path().into(), folders: ["demos", "music"].map(|k| (format!("CSDB-{k}-year-party-group"), k.to_string())).into() };
    for f in [
        "demos/2024/Fjälldata 2024/C64 Demo/01. Triad/a.d64",
        // Filed twice, once with its name garbled. The second has an entry of its own as well.
        "demos/2024/Fj\u{c3}\u{a4}lldata 2024/C64 Demo/01. Triad/a.d64",
        "demos/2024/Fj\u{c3}\u{a4}lldata 2024/C64 Demo/02. Dane/b.d64",
        "music/2024/FJÄLLDATA 2024/C64 Music/01. Laxity/c.sid",
        "demos/2023/Fjälldata 2024/C64 Demo/01. Wrong/d.d64",
    ] { touch(d.path(), f) }
    let got: Vec<String> = entrants(2024, "Fjälldata 2024", None, &[], None, &lib).into_iter().flat_map(|c| c.1).map(|e| e.release.group).collect();
    assert_eq!(got, ["Triad", "Dane", "Laxity"]);
}

#[test]
fn the_newest_list_says_what_a_folder_holds() {
    let d = tempfile::tempdir().unwrap();
    let (c, at) = ("CSDB-demos-year-party-group", "2026/Zoo 2026/C64 Demo/01. Light");
    let lib = Library { root: d.path().into(), folders: [(c.to_string(), "P".to_string())].into() };
    touch(d.path(), &format!("P/{at}/a.d64"));
    let list = |v: &str, id, name| { let mut e = entry(c, at, id, name, "Light", 2026); e.version = v.into(); e };
    let all = merge(vec![list("5.1.9", 1, "Old"), list("5.1.10", 2, "New")]);
    // The same from either update, or a star would depend on where it was opened.
    for (version, new) in [(Some("5.1.10"), true), (Some("5.1.9"), true), (None, false)] {
        let e = entrants(2026, "Zoo 2026", None, &all, version, &lib).remove(0).1.remove(0);
        assert_eq!((e.release.name.as_str(), e.new), ("New", new), "{version:?}");
    }
}
