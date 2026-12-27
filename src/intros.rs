//! Finds single crack intros in their groups' folders, and chooses the next one to show.
use crate::{discs::Rng, index::Index, library::{everything, Library}, model::{Entry, Kind, Release}, saves::fingerprint, shelf, sides::extension, store::Store};
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension, Row, Transaction, TransactionBehavior::Immediate};
use std::{collections::HashSet, fs, path::Path, thread};

pub const COLLECTIONS: [&str; 2] = ["C64ORG-intros", "CSDB-intros"];
/// What has been shown, by key.
pub const SHOWN: &str = "shown intro";
/// An intro is known by its contents, because updates renumber the files.
const KEY: &str = "intro ";
/// Folders read between looks at whether to stop.
const BATCH: usize = 64;
const READERS: usize = 8;

/// A group's name as it is written elsewhere: "Faction_ The [TF]" is "The Faction".
pub fn group_name(folder: &str) -> String {
    if folder.starts_with('_') { return String::new() }
    let name = if folder.ends_with(']') { folder.rsplit_once(" [").map_or(folder, |n| n.0) } else { folder };
    match name.strip_suffix("_ The") { Some(n) if !n.contains('+') => format!("The {n}"), _ => name.into() }
}

pub(crate) fn note(collection: &str) -> String { format!("intros of {collection}") }
/// Collections with intros that haven't all been found.
fn unread(i: &Index) -> Vec<(&'static str, String)> {
    let marks = i.marks();
    COLLECTIONS.into_iter().filter_map(|c| Some((c, marks.get(c)?.clone()))).filter(|(c, m)| i.note(&note(c)).as_ref() != Some(m)).collect()
}

/// Lists the intros of collections that have changed, keeping the old ones until then. `found` is called as they turn up. Says whether there was anything to do.
pub fn find(i: &Index, lib: &Library, stop: &dyn Fn() -> bool, found: &dyn Fn()) -> Result<bool> {
    let unread = unread(i);
    for (c, mark) in &unread {
        let Some(base) = lib.folders.get(*c).map(|f| lib.root.join(f)) else { continue };
        let folders: Vec<String> = i.0.prepare("SELECT path FROM copies WHERE collection = ?1 AND path NOT IN (SELECT folder FROM intros WHERE collection = ?1 AND mark = ?2) ORDER BY path")?.query_map([c, mark.as_str()], |r| r.get(0))?.flatten().collect();
        let check = || if stop() || !lib.connected() { bail!("interrupted") } else { Ok(()) };
        for batch in folders.chunks(BATCH) {
            check()?;
            let read: Vec<(&String, String, String)> = thread::scope(|s| {
                let all: Vec<_> = batch.chunks(BATCH / READERS).map(|part| { let base = &base; s.spawn(move || part.iter().flat_map(|f| programs(base, f)).collect::<Vec<_>>()) }).collect();
                all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
            });
            // A folder counts as read once it has anything here, so don't keep half of one.
            check()?;
            let t = Transaction::new_unchecked(&i.0, Immediate)?;
            for folder in batch { t.execute("DELETE FROM intros WHERE collection = ? AND folder = ?", params![c, folder])?; }
            for (folder, path, print) in read {
                let group = group_name(folder.rsplit('/').next().unwrap_or(folder));
                t.execute("INSERT OR REPLACE INTO intros VALUES(?, ?, ?, ?, ?, ?)", params![c, path, folder, group, format!("{KEY}{print}"), mark])?;
            }
            t.commit()?;
            found()
        }
        check()?;
        i.0.execute("DELETE FROM intros WHERE collection = ? AND mark != ?", params![c, mark])?;
        i.set_note(&note(c), mark)?;
    }
    Ok(!unread.is_empty())
}
/// The programs in a group's folder: where each is, and what is in it.
fn programs<'a>(base: &Path, folder: &'a String) -> Vec<(&'a String, String, String)> {
    everything(&base.join(folder)).into_values().filter(|f| extension(f) == "prg").filter_map(|f| {
        let path = f.strip_prefix(base).ok()?.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>()?.join("/");
        Some((folder, path, fingerprint(&fs::read(&f).ok()?)))
    }).collect()
}

/// How many different ones there are.
pub fn count(i: &Index) -> Result<usize> { Ok(i.0.query_row("SELECT count(DISTINCT key) FROM intros", [], |r| r.get::<_, i64>(0))? as usize) }

/// Identical files are together, and the best place to run it from is first. CSDb's folders are named as groups are elsewhere.
const IN_ORDER: &str = "ORDER BY key, grp = '', collection DESC, path";
fn release(r: &Row) -> rusqlite::Result<Release> {
    let (key, collection, path, group): (String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
    let name = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Release { key, id: None, name: name.clone(), group: group.clone(), year: 0, kind: Kind::Intro, entries: vec![Entry { version: String::new(), collection, path, id: None, name, group, year: 0 }] })
}

/// Every different intro, and whether that is all of them.
pub struct List { pub all: Vec<Release>, pub complete: bool }
pub fn list(i: &Index) -> Result<List> {
    let mut all: Vec<Release> = i.0.prepare(&format!("SELECT key, collection, path, grp FROM intros {IN_ORDER}"))?.query_map([], release)?.flatten().collect();
    all.dedup_by(|b, a| a.key == b.key);
    Ok(List { all, complete: unread(i).is_empty() })
}

/// An intro that hasn't been shown, by another group than the last if possible. Also says whether everything had been, so it starts again.
pub fn next(list: &List, shown: &HashSet<String>, gone: &HashSet<String>, last: &str, rng: &mut Rng) -> Option<(Release, bool)> {
    let there = || list.all.iter().filter(|r| !gone.contains(&r.key));
    let mut pool: Vec<&Release> = there().filter(|r| !shown.contains(&r.key)).collect();
    let again = pool.is_empty();
    if again { pool = there().collect() }
    let others: Vec<&Release> = pool.iter().copied().filter(|r| r.group.is_empty() || r.group != last).collect();
    if !others.is_empty() { pool = others }
    if pool.is_empty() { return None }
    // Until all have been found, there is more to come.
    Some((pool[rng.below(pool.len())].clone(), again && list.complete))
}

/// Its program, unless an update has put another in its place.
fn contents(lib: &Library, r: &Release) -> Option<Vec<u8>> { fs::read(lib.files(r).first()?).ok().filter(|b| format!("{KEY}{}", fingerprint(b)) == r.key) }

/// Chooses the next one and copies it to `to`, so nothing that runs can write to the library.
pub fn prepare(index: &Path, lib: &Library, shown: &HashSet<String>, last: &str, rng: &mut Rng, to: &Path) -> Result<(Release, bool)> {
    let connected = || if lib.connected() { Ok(()) } else { bail!("The drive with your Assembly64 library isn't connected, so the show has stopped.") };
    connected()?;
    let list = list(&Index::look_at(index)?)?;
    let mut gone = HashSet::new();
    loop {
        connected()?;
        let Some((r, again)) = next(&list, shown, &gone, last, rng) else { bail!("There are no intros to show yet.") };
        let Some(program) = contents(lib, &r) else { gone.insert(r.key); continue };
        if let Some(d) = to.parent() { fs::create_dir_all(d)? }
        fs::write(to, program)?;
        return Ok((r, again))
    }
}

pub fn is_intro(key: &str) -> bool { key.starts_with(KEY) }
/// The same intro where it is now, if it is still in the library.
pub fn as_it_was(index: &Path, lib: &Library, r: &Release) -> Option<Release> {
    if contents(lib, r).is_some() { return Some(r.clone()) }
    let i = Index::look_at(index).ok()?;
    let mut q = i.0.prepare(&format!("SELECT key, collection, path, grp FROM intros WHERE key = ? {IN_ORDER}")).ok()?;
    let found = q.query_map([&r.key], release).ok()?.flatten().find(|r| contents(lib, r).is_some());
    found
}

/// Points starred intros at their files again, after an update has renamed those.
pub fn follow_stars(s: &Store, i: &Index) -> Result<()> {
    for (key, r) in s.all::<Release>(shelf::RELEASES).into_iter().filter(|r| is_intro(&r.0)) {
        let there = r.entries.first().is_some_and(|e| i.0.query_row("SELECT 1 FROM intros WHERE collection = ? AND path = ? AND key = ?", [&e.collection, &e.path, &key], |_| Ok(())).is_ok());
        if there { continue }
        let now = i.0.query_row(&format!("SELECT key, collection, path, grp FROM intros WHERE key = ? {IN_ORDER} LIMIT 1"), [&key], release).optional()?;
        // Only if the star is still there.
        if let Some(now) = now { s.change(shelf::RELEASES, &key, |r: &mut Release| { *r = now; true })? }
    }
    Ok(())
}
