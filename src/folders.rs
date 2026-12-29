//! Works out titles, groups and years from Assembly64's folders. Only ever reads.
use crate::{library::{everything, shelf_letter, Library, GAMES}, model::Kind, party::{holds_parties, repair, without_second_copies}};
use anyhow::{bail, Result};
use regex::Regex;
use std::{collections::HashMap, fs, path::PathBuf, sync::LazyLock};

/// One release's folder, or a tune that is a file of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    /// Written the way update lists do, so the library can find it again.
    pub path: String,
    /// `None` when the folders only say who made it.
    pub title: Option<String>,
    pub group: Option<String>,
    /// 0 when unknown.
    pub year: i32,
    /// What to call it without a title.
    pub label: String,
    /// The names of its files, for collections that can only be matched by them.
    pub files: Vec<String>,
}

pub const ONELOAD: &str = "OneLoad64";

/// What each level of folders holds.
#[derive(Clone, Copy, PartialEq)]
enum Level { Title, Group, Year, Party, Compo, Entry, Letter, Range, Other }
use Level::*;

fn levels(collection: &str) -> Option<&'static [Level]> {
    Some(match collection {
        GAMES => &[Letter, Range, Title, Group, Title],
        "GAMEBase-games" => &[Letter, Range, Title],
        "CSDB-games-4k" => &[Letter, Title, Group],
        "CSDB-demos" | "CSDB-demos-onefile" | "C64COM-demos" | "CSDB-charts" => &[Letter, Group, Title],
        "CSDB-demos-year" => &[Year, Group, Title],
        "CSDB-demos-rating-year-group" => &[Other, Year, Group, Title],
        "CSDB-demos-top500" => &[Other, Title],
        "Blast-from-the-past" => &[Title],
        ONELOAD => &[Other, Letter, Title],
        c if c.ends_with("-year-party-group") => &[Year, Party, Compo, Entry],
        c if c.contains("-year-top") => &[Year, Title],
        c if c.contains("-top") => &[Title],
        c if c.ends_with("intros") => &[Letter, Group],
        "CSDB-music" | "CSDB-graphics" | "CSDB-tools" | "CSDB-discmags" | "C64COM-games" | "C64Tapes-org" => &[Letter, Title],
        c if c.starts_with("CSDB-") || c.starts_with("Guybrush-") || ["Assembly64-crt", "Assembly64-d71", "Assembly64-d81"].contains(&c) => &[Letter, Title],
        _ => return None,
    })
}
/// Collections whose folders hold many tunes each.
fn tunes(collection: &str) -> bool { collection.starts_with("HVSC") || ["Assembly64-2sid", "Assembly64-3sid"].contains(&collection) }
/// Collections that don't say who made a release, so an entry in a competition can only be matched by its files.
pub fn known_by_files(collection: &str) -> bool { ["CSDB-music", "CSDB-graphics"].contains(&collection) }
/// Lists of the best releases, which are all in another collection too.
pub fn is_top(collection: &str) -> bool { collection.contains("-top") }

/// Reads a whole collection. Fails if it is told to stop or the drive goes away.
pub fn read(lib: &Library, collection: &str, stop: &dyn Fn() -> bool) -> Result<Vec<Copy>> {
    let Some(folder) = lib.folders.get(collection) else { bail!("no such collection") };
    let mut r = Reader { base: lib.root.join(folder), collection, stop, out: vec![] };
    if tunes(collection) { r.tunes(&mut vec![])? }
    else if let Some(l) = levels(collection) { r.level(l, &mut vec![])? }
    else { r.any(&mut vec![])? }
    if !r.base.is_dir() { bail!("the folder has gone") }
    if holds_parties(collection) { r.out = without_second_copies(r.out, |c| &c.path, |_| false, |c| everything(&r.base.join(&c.path)).into_keys().collect()) }
    // Neighbouring ranges can share a title. Those need their whole path to be told apart.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for c in &r.out { *seen.entry(short(collection, &c.path)).or_default() += 1 }
    for c in &mut r.out { let s = short(collection, &c.path); if seen[&s] == 1 { c.path = s } }
    Ok(r.out)
}

/// A path without its range folder, because those are renamed as they grow. The library looks in each of them, if the letter is the usual one.
pub fn short(collection: &str, path: &str) -> String {
    let ranges = levels(collection).is_some_and(|l| l.starts_with(&[Letter, Range]));
    match path.splitn(3, '/').collect::<Vec<_>>()[..] {
        [letter, range, rest] if ranges && range.contains(" - ") && shelf_letter(rest) == letter => rest.into(),
        _ => path.into(),
    }
}

struct Reader<'a> { base: PathBuf, collection: &'a str, stop: &'a dyn Fn() -> bool, out: Vec<Copy> }
impl Reader<'_> {
    /// The folders and files here.
    fn list(&self, at: &[String]) -> Result<(Vec<String>, Vec<String>)> {
        if (self.stop)() { bail!("stopped") }
        let dir = at.iter().fold(self.base.clone(), |p, n| p.join(n));
        let (mut dirs, mut files) = (vec![], vec![]);
        // One unreadable folder shouldn't hide the rest; a missing drive is noticed at the end.
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            if name.starts_with('.') { continue }
            if e.file_type().is_ok_and(|t| t.is_dir()) { dirs.push(name) } else { files.push(name) }
        }
        dirs.sort();
        Ok((dirs, files))
    }

    fn level(&mut self, levels: &[Level], at: &mut Vec<String>) -> Result<()> {
        if at.len() == levels.len() { self.add(levels, at); return Ok(()) }
        let (dirs, files) = self.list(at)?;
        // Updates put a game's files straight into its group's folder.
        if !files.is_empty() && at.len() + 1 == levels.len() && levels[..at.len()].contains(&Title) { self.add(&levels[..at.len()], at) }
        for d in dirs {
            // What goes on a cartridge's chips. VICE can't run that, and the same games are in the folders beside it.
            if self.collection == ONELOAD && at.is_empty() && d == "bin" { continue }
            at.push(d); self.level(levels, at)?; at.pop();
        }
        Ok(())
    }

    fn add(&mut self, levels: &[Level], at: &[String]) {
        let top = is_top(self.collection);
        let last = |want: Level| levels.iter().rposition(|l| *l == want).map(|i| at[i].as_str());
        let year = last(Year).and_then(|y| y.parse().ok()).unwrap_or(0);
        let title = last(Title).map(|t| if top { unplaced(t).1 } else { t }.to_string());
        let (place, entrant) = last(Entry).map(unplaced).unwrap_or_default();
        let group = last(Group).map(String::from).or(last(Entry).map(|_| repair(entrant))).filter(|g| *g != "___MISC___");
        let label = match (last(Party).map(repair), last(Compo)) {
            (Some(p), Some(c)) if place > 0 => format!("{p}, {c}, {}", nth(place)),
            (Some(p), Some(c)) => format!("{p}, {c}"),
            _ => Kind::of_collection(self.collection).label().to_string(),
        };
        let files = if known_by_files(self.collection) { everything(&at.iter().fold(self.base.clone(), |p, n| p.join(n))).into_keys().collect() } else { vec![] };
        self.out.push(Copy { path: at.join("/"), title, group, year, label, files })
    }

    fn tunes(&mut self, at: &mut Vec<String>) -> Result<()> {
        let (dirs, files) = self.list(at)?;
        for f in files.iter().filter(|f| f.to_lowercase().ends_with(".sid")) {
            let title = f[..f.len() - 4].to_string();
            // Most tunes have a folder of their own, inside their composer's.
            // Its name loses some of the punctuation.
            let bare = |n: &str| n.trim_end_matches(".sid").chars().filter(|c| c.is_alphanumeric()).collect::<String>();
            let own = at.last().is_some_and(|d| bare(d) == bare(&title));
            let above = &at[..at.len() - usize::from(own)];
            let composer = above.iter().skip(1).rfind(|d| !d.eq_ignore_ascii_case("worktunes")).filter(|_| self.collection == "HVSC-musicians");
            let path = at.iter().chain([f]).cloned().collect::<Vec<_>>().join("/");
            self.out.push(Copy { path, title: Some(title.replace('_', " ")), group: composer.map(|c| c.replace('_', " ")), year: 0, label: "Music".into(), files: vec![] })
        }
        for d in dirs { at.push(d); self.tunes(at)?; at.pop(); }
        Ok(())
    }

    /// A collection nobody has described: the first folder with files in it is a release.
    fn any(&mut self, at: &mut Vec<String>) -> Result<()> {
        let (dirs, files) = self.list(at)?;
        if let (false, Some(name)) = (files.is_empty(), at.last()) {
            self.out.push(Copy { path: at.join("/"), title: Some(name.clone()), group: None, year: 0, label: String::new(), files: vec![] });
            return Ok(())
        }
        if at.len() < 6 { for d in dirs { at.push(d); self.any(at)?; at.pop(); } }
        Ok(())
    }
}

/// Splits "081. (9.4) Title" into its place and title.
fn unplaced(name: &str) -> (u32, &str) {
    static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)\. (?:\(\d+(?:\.\d+)?\) )?(.+)$").unwrap());
    PLACE.captures(name).map(|c| (c[1].parse().unwrap_or(0), c.get(2).map_or(name, |m| m.as_str()))).unwrap_or((0, name))
}

fn nth(n: u32) -> String {
    let end = match (n % 10, n % 100) { (_, 11..=13) => "th", (1, _) => "st", (2, _) => "nd", (3, _) => "rd", _ => "th" };
    format!("{n}{end}")
}
