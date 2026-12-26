//! Puts a competition back together from the separate demo, graphics and music folders.
use crate::{csdb::Event, library::{subfolders, Library}, model::{merge, Entry, Kind, Release}};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Entrant { pub release: Release, pub place: u32, pub new: bool }

struct Folder { entry: Entry, compo: String, place: u32, files: String }

/// Every entry in the library, by category. CSDb's results supply the titles;
/// without them, entries are named after their group.
pub fn entrants(party: &str, event: Option<&Event>, new: &[Release], lib: &Library) -> Vec<(String, Vec<Entrant>)> {
    let mut folders = folders(party, lib);
    let mut left: Vec<_> = event.map(|e| e.entries.clone()).unwrap_or_default();
    let mut done: Vec<(Folder, bool)> = vec![];
    let mut give = |mut f: Folder, id: Option<u32>, name: &str, new: bool| {
        (f.entry.id, f.entry.name) = (id, name.into());
        done.push((f, new));
    };
    // The update's own list says exactly which folder is which.
    folders = folders.into_iter().filter_map(|f| {
        let Some(r) = new.iter().find(|r| r.entries.iter().any(|e| e.collection == f.entry.collection && e.path == f.entry.path)) else { return Some(f) };
        left.retain(|e| Some(e.id) != r.id);
        give(f, r.id, &r.name, true);
        None
    }).collect();
    // Then titles that show in the file names, then whoever is alone in a place.
    for by_title in [true, false] {
        let mut rest: Vec<Folder> = vec![];
        let places: Vec<(String, u32)> = folders.iter().map(|f| (f.compo.to_lowercase(), f.place)).collect();
        for f in folders {
            let at = (f.compo.to_lowercase(), f.place);
            let same: Vec<usize> = left.iter().enumerate().filter(|(_, e)| (e.compo.to_lowercase(), e.place) == at).map(|(i, _)| i).collect();
            let hit = if by_title { same.iter().copied().find(|i| { let t = letters(&left[*i].name); !t.is_empty() && f.files.contains(t.get(..10).unwrap_or(&t)) }) }
                else { same.first().copied().filter(|_| f.place > 0 && same.len() == 1 && places.iter().filter(|p| **p == at).count() == 1) };
            match hit { Some(i) => { let e = left.remove(i); give(f, Some(e.id), &e.name, false) } None => rest.push(f) }
        }
        folders = rest;
    }
    for f in folders { let g = f.entry.group.clone(); give(f, None, &g, false) }

    done.sort_by_key(|(f, _)| (Kind::of_collection(&f.entry.collection), f.compo.clone(), if f.place == 0 { u32::MAX } else { f.place }, f.entry.name.to_lowercase()));
    let mut out: Vec<(String, Vec<Entrant>)> = vec![];
    for (f, new) in done {
        let mut release = merge(vec![f.entry]).remove(0);
        if release.id.is_none() { release.key = format!("{}|{}", release.entries[0].collection, release.entries[0].path) }
        let e = Entrant { release, place: f.place, new };
        match out.last_mut() { Some((c, v)) if *c == f.compo => v.push(e), _ => out.push((f.compo, vec![e])) }
    }
    out
}

fn folders(party: &str, lib: &Library) -> Vec<Folder> {
    let mut out = vec![];
    for (collection, base) in lib.folders.iter().filter(|(c, _)| c.ends_with("-party-group")) {
        for year in subfolders(&lib.root.join(base)) {
            for compo in subfolders(&year.join(party)) {
                for dir in subfolders(&compo) {
                    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let (number, group) = match name(&dir).split_once(". ") { Some((n, g)) if n.parse::<u32>().is_ok() => (n.parse().unwrap_or(0), g.to_string()), _ => (0, name(&dir)) };
                    let entry = Entry { version: String::new(), collection: collection.clone(), path: format!("{}/{party}/{}/{}", name(&year), name(&compo), name(&dir)), id: None, name: group.clone(), group, year: name(&year).parse().unwrap_or(0) };
                    let files = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| letters(&f.file_name().to_string_lossy()) + " ").collect();
                    out.push(Folder { entry, compo: name(&compo), place: number, files });
                }
            }
        }
    }
    out
}

/// Plain letters and digits, so "Micro Beat" matches "vn-micro_beat.prg".
fn letters(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect() }
