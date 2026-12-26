use super::{entry, touch};
use crate::{csdb::{Event, EventEntry}, library::Library, model::merge, party::entrants};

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

    let got: Vec<_> = entrants(P, Some(&event), &new, &lib).into_iter().map(|(c, e)| (c, e.into_iter().map(|e| (e.place, e.release.name, e.release.group, e.new)).collect::<Vec<_>>())).collect();
    let t = |p, n: &str, g: &str, new| (p, n.to_string(), g.to_string(), new);
    assert_eq!(got, [
        ("C64 Demo".to_string(), vec![t(1, "Pipes'n'Lines", "Dual Crew", true), t(2, "Un-named", "Camelot", false)]),
        ("C64 Graphics".into(), vec![t(9, "Pixel Punx", "Pixel Punx", false)]), // unknown to CSDb: named after its folder
        ("C64 Music".into(), vec![t(2, "All Your SIDbase", "Fairlight", false), t(2, "Micro Beat", "Lethargy", false)]),
    ]);

    // Without CSDb every entry is still there and can still be run.
    let offline = entrants(P, None, &new, &lib);
    assert_eq!(offline.iter().map(|c| c.1.len()).sum::<usize>(), 5);
    assert!(offline.iter().flat_map(|c| &c.1).all(|e| !lib.files(&e.release).is_empty()));
}
