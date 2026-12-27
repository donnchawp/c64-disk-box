//! Competitions: which folders belong to one, and what was entered in it.
use crate::{csdb::Event, library::{everything, subfolders, Library}, model::{merge, Entry, Kind, Release}, store::version_number};
use regex::Regex;
use std::{collections::HashMap, path::Path, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq)]
pub struct Entrant { pub release: Release, pub place: u32, pub new: bool, /** An update's list says exactly what this is. */ pub listed: bool }

/// What an entry's folder says: "2026/Zoo 2026/C64 Demo/01. Light".
pub struct Spot<'a> { pub year: i32, pub party: &'a str, pub compo: &'a str, pub place: u32, pub who: &'a str }

/// Collections that sort entries by competition.
pub fn holds_parties(collection: &str) -> bool { collection.ends_with("-year-party-group") }

pub fn spot(path: &str) -> Option<Spot<'_>> {
    let [year, party, compo, entry] = path.split('/').collect::<Vec<_>>()[..] else { return None };
    let (place, who) = unplaced(entry);
    Some(Spot { year: year.parse().unwrap_or(0), party, compo, place, who })
}
fn unplaced(entry: &str) -> (u32, &str) {
    match entry.split_once(". ") { Some((n, who)) if n.bytes().all(|b| b.is_ascii_digit()) => (n.parse().unwrap_or(0), who), _ => (0, entry) }
}

/// Undoes a known mistake in some folder names, where each accented letter became two others.
pub fn repair(name: &str) -> String {
    const ODD: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    // The Mac may store an accent apart from its letter.
    let whole: String = name.nfc().collect();
    let bytes: Option<Vec<u8>> = whole.chars().map(|c| ODD.iter().position(|o| *o == c).map(|i| 0x80 + i as u8).or(u8::try_from(c as u32).ok())).collect();
    bytes.and_then(|b| String::from_utf8(b).ok()).map(|s| s.nfc().collect()).unwrap_or(whole)
}

/// The same for every folder of one competition, and different for every other.
pub fn competition(year: i32, name: &str) -> String { format!("{year}|{}", repair(name).to_lowercase()) }

/// The same for a competition's other years: "x" for X96 and X2026.
pub fn series(name: &str) -> String {
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+?)[\s\-#'$]*(?:(?:19|20)\d\d|\d{1,2}|\b[ivxl]{2,})$").unwrap());
    let mut s = repair(name).to_lowercase().trim().to_string();
    while let Some(shorter) = END.captures(&s).map(|c| c[1].trim().to_string()) { s = shorter }
    s
}

/// Assembly64 has some competitions twice, once with a garbled name. Keeps one of each entry with the same files, the first of the best named.
pub fn without_second_copies<T>(all: Vec<T>, path: impl Fn(&T) -> &str, better: impl Fn(&T) -> bool, files: impl Fn(&T) -> Vec<String>) -> Vec<T> {
    let mut same: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, t) in all.iter().enumerate() {
        let Some(s) = spot(path(t)) else { continue };
        same.entry((competition(s.year, s.party), format!("{}/{}/{}", s.compo, s.place, repair(s.who)).to_lowercase())).or_default().push(i)
    }
    let mut keep = vec![true; all.len()];
    for mut group in same.into_values().filter(|g| g.len() > 1) {
        group.sort_by_key(|&i| (!better(&all[i]), repair(path(&all[i])) != path(&all[i]).nfc().collect::<String>(), i));
        let mut seen: Vec<Vec<String>> = vec![];
        for i in group { let f = files(&all[i]); if seen.contains(&f) { keep[i] = false } else { seen.push(f) } }
    }
    let mut keep = keep.into_iter();
    all.into_iter().filter(|_| keep.next() == Some(true)).collect()
}

struct Folder { entry: Entry, compo: String, place: u32, files: Vec<String> }

/// Every entry in the library, by category. Titles come from the update lists in `listed` and CSDb's results;
/// without them, entries are named after their group. Those that `version` brought are marked as new.
/// The newest list says what a folder is, whichever update it is opened from, so that it always has the same key.
pub fn entrants(year: i32, party: &str, event: Option<&Event>, listed: &[Release], version: Option<&str>, lib: &Library) -> Vec<(String, Vec<Entrant>)> {
    type Named = (Folder, bool, bool);
    let find = |f: &Folder| {
        let all: Vec<_> = listed.iter().flat_map(|r| r.entries.iter().map(move |e| (r, e))).filter(|(_, e)| e.collection == f.entry.collection && e.path == f.entry.path).collect();
        let new = all.iter().any(|(_, e)| Some(e.version.as_str()) == version);
        all.into_iter().max_by_key(|(_, e)| version_number(&e.version)).map(|(r, _)| (r, new))
    };
    let folders = without_second_copies(folders(year, party, lib), |f| &f.entry.path, |f| find(f).is_some(), |f| f.files.clone());
    let mut left: Vec<_> = event.map(|e| e.entries.clone()).unwrap_or_default();
    let mut done: Vec<Named> = vec![];
    // An update's own list says exactly which folder is which.
    let mut folders: Vec<Folder> = folders.into_iter().filter_map(|mut f| {
        let Some((r, new)) = find(&f) else { return Some(f) };
        left.retain(|e| Some(e.id) != r.id);
        (f.entry.id, f.entry.name) = (r.id, r.name.clone());
        done.push((f, new, true));
        None
    }).collect();
    // Then titles that show in the file names, then whoever is alone in a place.
    for by_title in [true, false] {
        let mut rest: Vec<Folder> = vec![];
        let places: Vec<(String, u32)> = folders.iter().map(|f| (f.compo.to_lowercase(), f.place)).collect();
        for mut f in folders {
            let at = (f.compo.to_lowercase(), f.place);
            let same: Vec<usize> = left.iter().enumerate().filter(|(_, e)| (e.compo.to_lowercase(), e.place) == at).map(|(i, _)| i).collect();
            let hit = if by_title { same.iter().copied().find(|i| { let t = letters(&left[*i].name); !t.is_empty() && f.files.iter().any(|n| letters(n).contains(t.get(..10).unwrap_or(&t))) }) }
                else { same.first().copied().filter(|_| f.place > 0 && same.len() == 1 && places.iter().filter(|p| **p == at).count() == 1) };
            match hit { Some(i) => { let e = left.remove(i); (f.entry.id, f.entry.name) = (Some(e.id), e.name); done.push((f, false, false)) } None => rest.push(f) }
        }
        folders = rest;
    }
    done.extend(folders.into_iter().map(|f| (f, false, false)));

    // By group and not by title, so nothing moves when a title turns up.
    done.sort_by_key(|(f, ..)| (Kind::of_collection(&f.entry.collection), f.compo.clone(), if f.place == 0 { u32::MAX } else { f.place }, f.entry.group.to_lowercase(), f.entry.path.clone()));
    let mut out: Vec<(String, Vec<Entrant>)> = vec![];
    for (f, new, listed) in done {
        let mut release = merge(vec![f.entry]).remove(0);
        if release.id.is_none() { release.key = format!("{}|{}", release.entries[0].collection, release.entries[0].path) }
        let e = Entrant { release, place: f.place, new, listed };
        match out.last_mut() { Some((c, v)) if *c == f.compo => v.push(e), _ => out.push((f.compo, vec![e])) }
    }
    out
}

fn folders(year: i32, party: &str, lib: &Library) -> Vec<Folder> {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let wanted = competition(year, party);
    let mut out = vec![];
    for (collection, base) in lib.folders.iter().filter(|(c, _)| holds_parties(c)) {
        for folder in subfolders(&lib.root.join(base).join(year.to_string())).into_iter().filter(|p| competition(year, &name(p)) == wanted) {
            for compo in subfolders(&folder) {
                for dir in subfolders(&compo) {
                    let entry = name(&dir);
                    let (place, who) = unplaced(&entry);
                    let group = repair(who);
                    let path = format!("{year}/{}/{}/{entry}", name(&folder), name(&compo));
                    let e = Entry { version: String::new(), collection: collection.clone(), path, id: None, name: group.clone(), group, year };
                    out.push(Folder { entry: e, compo: name(&compo), place, files: everything(&dir).into_keys().collect() });
                }
            }
        }
    }
    out
}

/// Plain letters and digits, so "Micro Beat" matches "vn-micro_beat.prg".
/// Whether CSDb's name for a party is this folder's, which may be garbled or have lost some punctuation.
pub fn same_name(a: &str, b: &str) -> bool {
    let (x, y) = (letters(&repair(a)), letters(&repair(b)));
    competition(0, a) == competition(0, b) || (!x.is_empty() && x == y)
}
fn letters(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect() }
