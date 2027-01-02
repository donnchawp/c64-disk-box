//! Finds releases inside the Assembly64 library. Only ever reads.
use crate::{capture::{day, parse_list, Captured}, model::{Kind, Release}, sides::{extension, sides}, vice::takes_memory};
use serde::Deserialize;
use std::{collections::{BTreeMap, HashMap, HashSet}, fs, path::{Component, Path, PathBuf}, time::{Duration, SystemTime}};

/// What each collection is called and which folder it lives in.
#[derive(Clone, Debug, Default)]
pub struct Library { pub root: PathBuf, pub folders: HashMap<String, String> }

/// Titles in each of the games collection's range folders.
pub type Snapshot = BTreeMap<String, Vec<String>>;

pub const GAMES: &str = "CSDB-games";
/// Best to run first.
const PLAYABLE: [&str; 9] = ["d64", "d71", "d81", "g64", "crt", "prg", "t64", "tap", "sid"];

impl Library {
    pub fn detect(home: &Path) -> Option<Library> {
        #[derive(Deserialize)]
        struct Place { #[serde(rename = "encodedPath")] encoded: String }
        let read = |f: &str| fs::read_to_string(home.join(".assembly64").join(f)).ok();
        let places: Vec<Place> = serde_json::from_str(&read("db/worklocations_new.json")?).ok()?;
        let root = String::from_utf8(base64(&places.first()?.encoded)?).ok()?;
        Some(Library { root: root.into(), folders: folders(home) })
    }

    pub fn connected(&self) -> bool { self.root.is_dir() }

    /// The folder holding this release, preferring one that has something to run.
    pub fn find(&self, r: &Release) -> Option<PathBuf> {
        let spot = self.spot(r)?;
        if spot.is_file() { spot.parent().map(Path::to_path_buf) } else { Some(spot) }
    }

    /// Its folder, or its file if it is a tune that shares a folder with others.
    fn spot(&self, r: &Release) -> Option<PathBuf> {
        let dirs: Vec<PathBuf> = r.entries.iter().filter_map(|e| {
            let inside = Path::new(&e.path);
            // A list must not lead outside the library.
            if !inside.components().all(|c| matches!(c, Component::Normal(_))) { return None }
            let base = self.root.join(self.folders.get(&e.collection)?);
            let direct = base.join(inside);
            if direct.exists() { return Some(direct) }
            range_folders(&base, &e.path).into_iter().map(|d| d.join(inside)).find(|d| d.is_dir())
        }).collect();
        dirs.iter().find(|d| d.is_file() || !playable(d).is_empty()).or(dirs.first()).cloned()
    }

    /// Everything VICE can run, best first.
    pub fn files(&self, r: &Release) -> Vec<PathBuf> {
        let mut files = self.spot(r).map(|d| if d.is_file() { vec![d] } else { playable(&d) }).unwrap_or_default();
        // A tune is best in the SID player, even when it also comes as a program.
        if r.kind == Kind::Music { files.sort_by_key(|f| extension(f) != "sid") }
        files
    }

    /// What runs first, such as "D64", or "PRG + REU" if it needs a memory image too.
    pub fn format(&self, r: &Release) -> String {
        let files = self.files(r);
        let Some(first) = sides(&files, &r.name).first().or(files.first()).cloned() else { return String::new() };
        let more = if takes_memory(&first) && !self.memory(r, Some(&first)).is_empty() { " + REU" } else { "" };
        format!("{}{more}", extension(&first).to_uppercase())
    }

    /// Images of a memory expansion. They are data for a program, the likeliest for this one first: beside it, then named most like it.
    pub fn memory(&self, r: &Release, program: Option<&Path>) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = self.spot(r).filter(|d| d.is_dir()).map(|d| inside(&d)).unwrap_or_default().into_iter().map(|f| f.1).filter(|f| extension(f) == "reu").collect();
        let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let alike = |f: &Path| program.map_or(0, |p| stem(f).chars().zip(stem(p).chars()).take_while(|(a, b)| a == b).count());
        all.sort_by_cached_key(|f| (program.is_some_and(|p| p.parent() != f.parent()), std::cmp::Reverse(alike(f)), f.clone()));
        all
    }

    /// The list Assembly64 leaves in the library, unless it belongs to an older update.
    pub fn list_from_library(&self, collection: &str) -> Option<Captured> {
        let list = self.root.join(self.folders.get(collection)?).join(".releaselog.json");
        let installed = self.root.join(".db").join(format!("{collection}_db.json"));
        let versions: Vec<String> = serde_json::from_str(&fs::read_to_string(&installed).ok()?).ok()?;
        let (written, done) = (list.metadata().ok()?.modified().ok()?, installed.metadata().ok()?.modified().ok()?);
        if done.duration_since(written).is_ok_and(|age| age > Duration::from_secs(86400)) { return None }
        let version = versions.first()?.clone();
        let entries = parse_list(&fs::read_to_string(&list).ok()?, &version, collection).ok()?;
        Some(Captured { version, collection: collection.into(), seen: day(written), entries })
    }

    /// The version installed for a collection, and when.
    pub fn installed(&self, collection: &str) -> Option<(String, SystemTime)> {
        let f = self.root.join(".db").join(format!("{collection}_db.json"));
        let v: Vec<String> = serde_json::from_str(&fs::read_to_string(&f).ok()?).ok()?;
        Some((v.first()?.clone(), f.metadata().ok()?.modified().ok()?))
    }

    /// Collections that Assembly64 has installed but whose folders have gone.
    pub fn missing(&self) -> Vec<String> {
        let mut m: Vec<String> = self.folders.iter().filter(|(c, f)| !self.root.join(f).is_dir() && self.installed(c).is_some()).map(|(c, _)| c.clone()).collect();
        m.sort();
        // If the drive has just gone, that is not what happened.
        if self.connected() { m } else { vec![] }
    }

    pub fn games_snapshot(&self) -> Snapshot {
        let Some(base) = self.folders.get(GAMES).map(|f| self.root.join(f)) else { return Snapshot::new() };
        subfolders(&base).into_iter().flat_map(|letter| subfolders(&letter)).map(|range| {
            let titles = names(&range);
            (range.strip_prefix(&base).unwrap_or(&range).to_string_lossy().into_owned(), titles)
        }).collect()
    }

    /// The groups filed under a game title.
    pub fn game_groups(&self, range: &str, title: &str) -> Vec<String> {
        self.folders.get(GAMES).map(|f| names(&self.root.join(f).join(range).join(title))).unwrap_or_default()
    }
}

pub fn folders(home: &Path) -> HashMap<String, String> {
    #[derive(Deserialize)]
    struct Artifact { name: Option<String>, #[serde(rename = "absoluteInstallationPath")] path: Option<String> }
    let text = fs::read_to_string(home.join(".assembly64/persistent/artifacts.json")).unwrap_or_default();
    let all: Vec<Artifact> = serde_json::from_str(&text).unwrap_or_default();
    all.into_iter().filter_map(|a| Some((a.name?, a.path?))).collect()
}

pub fn new_titles(old: &Snapshot, new: &Snapshot) -> Vec<(String, String)> {
    // Compared as a whole, because range folders are renamed as they grow.
    let before: HashSet<&String> = old.values().flatten().collect();
    new.iter().flat_map(|(range, titles)| titles.iter().filter(|t| !before.contains(t)).map(move |t| (range.clone(), t.clone()))).collect()
}

/// Assembly64 splits games by first letter, then into folders such as "BOMB - BOOM".
fn range_folders(base: &Path, path: &str) -> Vec<PathBuf> {
    [shelf_letter(path).as_str(), "_Other"].iter().flat_map(|l| subfolders(&base.join(l))).collect()
}

/// The letter folder a title is filed under.
pub fn shelf_letter(title: &str) -> String {
    let first = title.chars().next().unwrap_or('_').to_ascii_uppercase();
    if first.is_ascii_digit() { "0-9".into() } else if first.is_ascii_alphabetic() { first.to_string() } else { "_Other".into() }
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    n.sort();
    n
}
pub fn subfolders(dir: &Path) -> Vec<PathBuf> {
    names(dir).into_iter().map(|n| dir.join(n)).filter(|p| p.is_dir()).collect()
}

/// Every file in a folder and those inside it, by its name in small letters.
pub fn everything(dir: &Path) -> BTreeMap<String, PathBuf> {
    fn walk(dir: &Path, depth: u8, out: &mut BTreeMap<String, PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') { continue }
            if e.file_type().is_ok_and(|t| t.is_dir()) { if depth < 3 { walk(&e.path(), depth + 1, out) } } else { out.insert(name, e.path()); }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, 0, &mut out);
    out
}

/// Whether a file is something to run, or what such a file needs.
pub fn runs(f: &Path) -> bool { let e = extension(f); e == "reu" || PLAYABLE.contains(&e.as_str()) }

/// Everything in a folder and those inside it, with how deep each is.
fn inside(dir: &Path) -> Vec<(u8, PathBuf)> {
    fn walk(dir: &Path, depth: u8, out: &mut Vec<(u8, PathBuf)>) {
        for p in names(dir).into_iter().map(|n| dir.join(n)) {
            if p.is_dir() { if depth < 3 { walk(&p, depth + 1, out) } } else { out.push((depth, p)) }
        }
    }
    let mut found = vec![];
    walk(dir, 0, &mut found);
    found
}

fn playable(dir: &Path) -> Vec<PathBuf> {
    let found = inside(dir);
    let mut files: Vec<_> = found.into_iter().filter_map(|(depth, p)| {
        let rank = PLAYABLE.iter().position(|e| *e == extension(&p))?;
        let name = p.file_name()?.to_string_lossy().to_lowercase();
        // "100percent" marks the finished version of a competition entry.
        Some(((depth, rank, !name.contains("100"), name), p))
    }).collect();
    files.sort();
    files.into_iter().map(|f| f.1).collect()
}

fn base64(s: &str) -> Option<Vec<u8>> {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        bits = (bits << 6 | ABC.iter().position(|a| *a == c)? as u32) & 0xff_ffff;
        n += 6;
        if n >= 8 { n -= 8; out.push((bits >> n) as u8) }
    }
    Some(out)
}
