//! What has been added to Assembly64 since the last update, and the files of those that were run.
use crate::{assembly::{kind_of, Assembly}, csdb::{Fetch, BIGGEST}, index::name_key, library::{runs, Library}, model::{merge, Entry, Release}, saves::safe, store::Store};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::{HashSet, VecDeque}, fs, path::{Path, PathBuf}};

/// The collection these say they are from. No update has one with this name.
const COLLECTION: &str = "Just released";
/// How many the server is asked for at once.
pub const PAGE: usize = 50;
/// This many in a row from an update mean that the rest are too. One alone may only have been changed since.
const ENOUGH: usize = 3;

/// Something on the server, as its list has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// CSDb's number.
    pub id: u32,
    pub category: u32,
    pub name: String,
    pub group: String,
    /// When it was released.
    pub date: Option<String>,
    /// When it was added or last changed, with the time.
    pub added: String,
    pub ai: bool,
}
impl Item {
    /// The day it was released, or as much of that as is known.
    pub fn day(&self) -> String {
        let d = self.date.as_deref().unwrap_or_default();
        // The server says 1 January when it only knows the year. This year's may really be from then.
        match d.strip_suffix("-01-01") { Some(year) if !self.added.starts_with(year) => year.into(), _ => d.into() }
    }

    pub fn release(&self) -> Release {
        let year = self.date.as_deref().and_then(|d| d.get(..4)?.parse().ok()).unwrap_or(0);
        let e = Entry { version: String::new(), collection: COLLECTION.into(), path: format!("{}/{}", self.category, self.id), id: Some(self.id), name: self.name.clone(), group: self.group.clone(), year };
        Release { key: self.id.to_string(), id: e.id, name: e.name.clone(), group: e.group.clone(), year, kind: kind_of(self.category).unwrap_or(crate::model::Kind::Other), entries: vec![e] }
    }
}

/// The server's list as far as it has been read, newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct List {
    /// When it was last checked, in seconds.
    pub asked: u64,
    pub items: Vec<Item>,
    /// How many that was on the server, where a few may be of no use here.
    pub read: usize,
    pub more: bool,
}
impl List {
    pub fn load(s: &Store) -> List { s.get("just released", "list").unwrap_or_default() }
    pub fn save(&self, s: &Store) -> Result<()> { s.put("just released", "list", self) }

    /// Adds an answer, which had `read` of them. `first` means it was from the top of the list.
    pub fn add(&mut self, page: Vec<Item>, read: usize, first: bool) {
        let ids: HashSet<u32> = page.iter().map(|i| i.id).collect();
        let more = read == PAGE;
        if !first {
            let known: HashSet<u32> = self.items.iter().map(|i| i.id).collect();
            self.items.extend(page.into_iter().filter(|i| !known.contains(&i.id)));
            (self.read, self.more) = (self.read + read, more);
            return
        }
        // Unless one is still where it was, there may be others between the two parts.
        let joins = self.items.iter().any(|i| page.iter().any(|p| (p.id, &p.added) == (i.id, &i.added)));
        let end = page.last().map(|i| i.added.clone()).unwrap_or_default();
        // One that should be in this part and isn't has been taken off the server.
        let older: Vec<Item> = if joins && more { std::mem::take(&mut self.items).into_iter().filter(|i| !ids.contains(&i.id) && i.added <= end).collect() } else { vec![] };
        self.more = more && (older.is_empty() || self.more);
        self.read = read + older.len();
        self.items = page;
        self.items.extend(older);
    }

    /// Those that no update has brought, and whether the server may have more of them.
    pub fn since_update(&self, s: &Store) -> (Vec<Item>, bool) {
        let lists = s.lists();
        let ids: HashSet<u32> = lists.iter().filter_map(|e| e.id).collect();
        // Some games are found without a number.
        let names: HashSet<String> = merge(lists.into_iter().filter(|e| e.id.is_none()).collect()).into_iter().map(|r| r.key).collect();
        let (mut new, mut row) = (vec![], 0);
        for i in &self.items {
            let r = i.release();
            if ids.contains(&i.id) || names.contains(&name_key(r.kind, &r.name, &r.group)) { row += 1 } else { row = 0; new.push(i.clone()) }
            if row == ENOUGH { return (new, false) }
        }
        (new, self.more)
    }
}

/// One of a release's files on the server.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct File { pub id: u32, pub path: String, pub size: u64 }

/// A release whose files are on their way.
pub struct Fetching { pub release: Release, left: Option<VecDeque<(File, PathBuf)>>, of: usize }
impl Fetching {
    pub fn new(release: Release) -> Fetching { Fetching { release, left: None, of: 0 } }

    /// Asks the server for one thing. Gives which file is next and how many there are, or nothing once they are all here.
    pub fn step(&mut self, server: &mut Assembly, s: &Store, fetch: &impl Fetch, downloads: &Path) -> Result<Option<(usize, usize)>> {
        let (category, id) = spot(&self.release).context("it isn't one of these")?;
        let (part, whole) = (downloads.join(".part"), folder(downloads, category, id));
        if whole.is_dir() {
            if !shelf(downloads).files(&self.release).is_empty() { return Ok(None) }
            // Somebody has emptied it.
            fs::remove_dir_all(&whole)?
        }
        let Some(left) = &mut self.left else {
            let files: Vec<File> = server.files(s, fetch, category, id)?.into_iter().filter(|f| runs(Path::new(&f.path))).collect();
            if files.iter().all(|f| f.path.to_lowercase().ends_with(".reu")) { bail!("it has nothing that can be run") }
            if files.iter().any(|f| f.size > BIGGEST) { bail!("it has a file that is too big") }
            let mut places = HashSet::new();
            let files: VecDeque<(File, PathBuf)> = files.into_iter().map(|f| {
                let place = inside(&f.path).filter(|p| places.insert(p.to_string_lossy().to_lowercase())).context("one of its files has a name that can't be used")?;
                Ok((f, place))
            }).collect::<Result<_>>()?;
            if part.exists() { fs::remove_dir_all(&part)? }
            self.of = files.len();
            self.left = Some(files);
            return Ok(Some((1, self.of)))
        };
        if let Some((f, place)) = left.pop_front() {
            let data = server.file(s, fetch, category, id, f.id)?;
            if data.len() as u64 != f.size { bail!("a file didn't arrive whole") }
            let to = part.join(place);
            fs::create_dir_all(to.parent().context("no folder")?)?;
            fs::write(&to, data)?;
        }
        if !left.is_empty() { return Ok(Some((self.of - left.len() + 1, self.of))) }
        fs::create_dir_all(whole.parent().context("no folder")?)?;
        // Only now can it be run.
        fs::rename(&part, &whole)?;
        Ok(None)
    }
}

/// The library looks this many folders deep for files.
const DEEP: usize = 3;

/// Where a file goes inside its release's folder, or nothing if that would lead out of it.
fn inside(path: &str) -> Option<PathBuf> {
    let parts: Vec<String> = path.split('/').map(|p| {
        if matches!(p, "" | "." | "..") { return None }
        // What it is must survive a name being shortened.
        let (stem, kind) = p.rsplit_once('.').filter(|k| k.1.len() < 5).map_or((p, String::new()), |(s, k)| (s, format!(".{k}")));
        let name = safe(&format!("{}{kind}", stem.chars().take(100).collect::<String>()));
        // Windows keeps these for itself, whatever comes after the dot.
        let first = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        let numbered = ["COM", "LPT"].iter().any(|d| first.strip_prefix(d).is_some_and(|n| n.chars().count() == 1));
        Some(if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) { format!("_{name}") } else { name })
    }).collect::<Option<_>>()?;
    Some(parts[parts.len().saturating_sub(DEEP + 1)..].iter().collect())
}

fn folder(downloads: &Path, category: u32, id: u32) -> PathBuf { downloads.join(category.to_string()).join(id.to_string()) }
fn spot(r: &Release) -> Option<(u32, u32)> {
    let e = r.entries.iter().find(|e| e.collection == COLLECTION)?;
    Some((e.path.split('/').next()?.parse().ok()?, e.id?))
}

/// Whether it came from the server's list, and not from the library.
pub fn is_fresh(r: &Release) -> bool { spot(r).is_some() }

/// Where it is kept that there are no files for this release: in the library, or on the server. One key can be both.
pub fn empty(r: &Release) -> &'static str { if is_fresh(r) { "absent" } else { "empty" } }

/// The fetched files, as a library with one collection.
pub fn shelf(downloads: &Path) -> Library { Library { root: downloads.into(), folders: [(COLLECTION.to_string(), String::new())].into() } }

/// What the library calls a release that has come in an update since. Anything else stays as it is.
pub fn arrived(s: &Store, r: &Release) -> Release {
    if !is_fresh(r) { return r.clone() }
    merge(s.lists().into_iter().filter(|e| e.id == r.id).collect()).pop().unwrap_or_else(|| r.clone())
}

/// The library's own if an update has brought it and its files are there, or else the release as it was.
pub fn best(s: &Store, library: Option<&Library>, r: &Release) -> Release {
    let theirs = arrived(s, r);
    if is_fresh(&theirs) || !is_fresh(r) || library.is_some_and(|l| !l.files(&theirs).is_empty()) { theirs } else { r.clone() }
}

/// CSDb's number for a game that an update brought without one, if exactly one here can be it.
pub fn number(list: &List, kind: crate::model::Kind, name: &str, group: &str) -> Option<u32> {
    let wanted = name_key(kind, name, group);
    let mut all = list.items.iter().map(|i| i.release()).filter(|r| name_key(r.kind, &r.name, &r.group) == wanted);
    all.next().filter(|_| all.next().is_none())?.id
}

/// Deletes the files of releases that the library has now.
pub fn tidy(s: &Store, library: &Library, downloads: &Path) {
    let here: Vec<(u32, PathBuf)> = crate::library::subfolders(downloads).iter().flat_map(|c| crate::library::subfolders(c)).filter_map(|d| Some((d.file_name()?.to_str()?.parse().ok()?, d))).collect();
    if here.is_empty() { return }
    let lists = s.lists();
    for (id, dir) in here {
        let theirs = merge(lists.iter().filter(|e| e.id == Some(id)).cloned().collect());
        if theirs.iter().any(|r| !library.files(r).is_empty()) { let _ = fs::remove_dir_all(dir); }
    }
}
