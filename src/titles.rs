//! Party folders only say who made an entry. The same files are elsewhere in the library, under their title.
use crate::{csdb::{Event, EventEntry}, index::{plain, Index}, library::{everything, Library}, model::{Kind, Release}};
use anyhow::Result;
use std::{collections::{BTreeMap, HashSet}, fs, path::{Path, PathBuf}, sync::mpsc::{Receiver, TryRecvError}, time::{Duration, Instant}};

/// Tell the window about new titles this often.
const SHOW: Duration = Duration::from_millis(300);

/// Collections that may have the title of an entry in this one, the likeliest first.
pub fn sources(collection: &str) -> &'static [&'static str] {
    match collection {
        "CSDB-demos-year-party-group" => &["CSDB-demos-year", "CSDB-demos"],
        "CSDB-music-year-party-group" => &["CSDB-music"],
        "CSDB-graphics-year-party-group" => &["CSDB-graphics"],
        _ => &[],
    }
}

/// Entries to find titles for. A new job ends the one before.
pub struct Job { pub number: u64, pub index: PathBuf, pub library: Library, pub entries: Vec<Release>, /** CSDb's results, if known. */ pub event: Option<Event> }
/// What an entry turned out to be.
pub struct Titled { /** Its folder, which never changes. */ pub place: String, /** The key it had. */ pub was: String, pub release: Release }
/// The folder of an entry, whether or not its title is known.
pub fn place_of(r: &Release) -> String { r.entries.last().map(|e| format!("{}|{}", e.collection, e.path)).unwrap_or_default() }

/// Works through the latest job, and gives titles as they are found.
pub fn run(jobs: Receiver<Job>, tell: impl Fn(u64, Vec<Titled>)) {
    let mut next: Option<Job> = None;
    while let Some(job) = next.take().or_else(|| jobs.recv().ok()) {
        let waiting = std::cell::RefCell::new(None);
        let stop = || loop {
            match jobs.try_recv() { Ok(j) => { waiting.replace(Some(j)); } Err(TryRecvError::Disconnected) => return true, Err(TryRecvError::Empty) => return waiting.borrow().is_some() }
        };
        if let Ok(index) = Index::look_at(&job.index) {
            let (mut found, mut shown) = (vec![], Instant::now());
            for r in &job.entries {
                if stop() { break }
                if let Some(t) = title_of(&index, &job.library, r, job.event.as_ref(), &stop) { found.push(Titled { place: place_of(r), was: r.key.clone(), release: t }) }
                if !found.is_empty() && shown.elapsed() > SHOW { tell(job.number, std::mem::take(&mut found)); shown = Instant::now() }
            }
            if !found.is_empty() { tell(job.number, found) }
        }
        next = waiting.into_inner()
    }
}

/// The release an entry turns out to be, as a search would find it.
pub fn title_of(index: &Index, lib: &Library, entry: &Release, event: Option<&Event>, stop: &dyn Fn() -> bool) -> Option<Release> {

    let e = entry.entries.first()?;
    let at = match index.title(&e.collection, &e.path) {
        Some(known) => known,
        None => {
            let marks = index.marks();
            let found = search(index, lib, entry, stop).ok()?;
            // Only an answer from a whole library is worth keeping. Some collections are listed but were never downloaded.
            let whole = sources(&e.collection).iter().filter(|c| lib.folders.get(**c).is_some_and(|f| lib.root.join(f).is_dir())).all(|c| marks.contains_key(*c)) && index.note("combined").as_deref() == Some("yes");
            if stop() || !lib.connected() { return None }
            if whole { let _ = index.set_title(&e.collection, &e.path, found.as_ref(), &marks); }
            found
        }
    };
    let (collection, path) = at?;
    let mut r = index.release_at(&collection, &path)?;
    // The files have shown its title, which says more about which result it is than a place does.
    if r.id.is_none() { if let Some(x) = event.and_then(|e| titled(e, &r.name)) { (r.id, r.name) = (Some(x.id), x.name.clone()) } }
    let mut r = named_by_csdb(r, entry);
    if r.group.is_empty() { r.group = entry.group.clone() }
    if r.year == 0 { r.year = entry.year }
    r.entries.push(e.clone());
    for x in &mut r.entries { x.id = r.id }
    Some(r)
}

/// The only result with this title.
fn titled<'a>(event: &'a Event, title: &str) -> Option<&'a EventEntry> {
    let title = plain(title);
    let mut all = event.entries.iter().filter(|e| !title.is_empty() && plain(&e.name) == title);
    all.next().filter(|_| all.next().is_none())
}

/// CSDb's own title for an entry is better than a folder's, unless it was a guess and the files say it is something else.
pub fn named_by_csdb(mut found: Release, entry: &Release) -> Release {
    if entry.id.is_some() && (found.id.is_none() || found.id == entry.id) { (found.id, found.name) = (entry.id, entry.name.clone()) }
    found
}

/// Where the title is, if exactly one fits.
fn search(index: &Index, lib: &Library, entry: &Release, stop: &dyn Fn() -> bool) -> Result<Option<(String, String)>> {
    let e = &entry.entries[0];
    let folder = |c: &str, path: &str| lib.folders.get(c).map(|f| lib.root.join(f).join(path));
    let own = folder(&e.collection, &e.path).map(|d| everything(&d)).unwrap_or_default();
    if own.is_empty() { return Ok(None) }
    // Nearly always the same release in both, so the years are looked at first and all of the group's demos only if need be.
    let demos = Kind::of_collection(&e.collection) == Kind::Demo;
    for (n, source) in sources(&e.collection).iter().enumerate() {
        let maybe = if demos { index.by_group(source, &entry.group, (n == 0).then_some(entry.year))? } else { index.by_files(source, &own.keys().collect::<Vec<_>>())? };
        let mut fit: Vec<(String, String)> = vec![];
        for (path, title) in maybe {
            if stop() { return Ok(None) }
            if folder(source, &path).is_some_and(|d| holds(&d, &own)) { fit.push((path, title)) }
        }
        if fit.is_empty() { continue }
        let titles: HashSet<String> = fit.iter().map(|f| plain(&f.1)).collect();
        return Ok(fit.into_iter().next().filter(|_| titles.len() == 1).map(|f| (source.to_string(), f.0)))
    }
    Ok(None)
}

/// Whether a folder has all of these files, with the same contents.
fn holds(dir: &Path, wanted: &BTreeMap<String, PathBuf>) -> bool {
    let there = everything(dir);
    let size = |p: &Path| p.metadata().ok().map(|m| m.len());
    wanted.iter().all(|(n, p)| there.get(n).is_some_and(|t| size(t).is_some() && size(t) == size(p)))
        && wanted.iter().all(|(n, p)| matches!((fs::read(p), fs::read(&there[n])), (Ok(a), Ok(b)) if a == b))
}
