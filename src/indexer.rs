//! Keeps the index up to date and answers searches, each in its own thread.
use crate::{dates::date_games, folders, intros, index::{Found, Index, Query}, library::{Library, GAMES}, shelf, store::Store};
use anyhow::Result;
use std::{mem::discriminant, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc::{Receiver, RecvTimeoutError}, Arc, Mutex, PoisonError}, time::{Duration, Instant, SystemTime}};

/// How often to look for changes that nothing announced, such as a drive being connected.
const LOOK: Duration = Duration::from_secs(60);
/// While reading for the first time, show what there is this often.
const SHOW: Duration = Duration::from_secs(20);

#[derive(Debug, PartialEq)]
pub enum Report {
    /// How many collections of how many have been read. `None` when finished.
    Reading(Option<(usize, usize)>),
    /// Searches may now give something else, and these keys have been replaced by others.
    Changed(Vec<(String, String)>),
    /// More intros have been found, and whether there may be others.
    Intros { finding: bool },
    /// Whether games are being dated.
    Dating(bool),
    Found(Query, Found),
}

pub enum Tell { /** Look for changes now. */ Look, Library(Library), Moved { db: PathBuf, index: PathBuf } }
pub enum Search { For(Query), Moved(PathBuf) }

/// What the threads need to know about each other.
#[derive(Default)]
pub struct Shared {
    /// Assembly64 isn't changing the library.
    pub settled: AtomicBool,
    /// Goes up when the index file is replaced.
    remade: AtomicU64,
    /// Held while reading, when the app's own files are open.
    pub busy: Mutex<()>,
}

/// `db` is the app's own data and `file` is the index. Neither stays open between readings, so they can be moved.
pub struct Reader { pub db: PathBuf, pub library: Option<Library>, pub file: PathBuf, pub shared: Arc<Shared> }

impl Reader {
    /// Reads whatever has changed.
    pub fn refresh(&self, tell: &dyn Fn(Report)) -> Result<()> {
        let shared = self.shared.clone();
        let _busy = shared.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let done = self.try_refresh(tell);
        let damaged = done.as_ref().is_err_and(|e| matches!(e.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code()), Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)));
        if damaged {
            Index::delete(&self.file);
            self.shared.remade.fetch_add(1, SeqCst);
            return self.try_refresh(tell)
        }
        done
    }

    fn try_refresh(&self, tell: &dyn Fn(Report)) -> Result<()> {
        let settled = || self.shared.settled.load(SeqCst);
        let Some(lib) = self.library.as_ref().filter(|l| l.connected() && settled()) else { return Ok(()) };
        let ((index, remade), store) = (Index::open_or_remake(&self.file)?, Store::open(&self.db)?);
        if remade { self.shared.remade.fetch_add(1, SeqCst); }
        let follow = || shelf::follow(&store, &|old| index.new_key(old));

        let had = index.marks();
        let mut wanted: Vec<(&String, String)> = lib.folders.keys().filter_map(|c| Some((c, mark(lib, c)?))).collect();
        let gone: Vec<&String> = had.keys().filter(|c| !wanted.iter().any(|w| w.0 == *c)).collect();
        // The drive may have gone while this was working that out.
        if !lib.connected() { return Ok(()) }
        for c in &gone { index.set_note("combined", "no")?; index.forget(c)? }
        wanted.retain(|(c, m)| had.get(*c) != Some(m));
        // The ones most likely to be searched for go first.
        wanted.sort_by_key(|(c, _)| (match c.as_str() { "CSDB-demos" => 0, GAMES => 1, _ => 2 }, c.to_string()));

        let mut shown = Instant::now();
        for (n, (c, before)) in wanted.iter().enumerate() {
            tell(Report::Reading(Some((n, wanted.len()))));
            let stop = || !settled();
            let read = folders::read(lib, c, &stop);
            if !settled() || !lib.connected() { break }
            // If it changed meanwhile, leave it for next time.
            let Ok(copies) = read else { continue };
            if mark(lib, c).as_ref() != Some(before) { continue }
            index.set_note("combined", "no")?;
            index.replace(c, before, &copies)?;
            if shown.elapsed() > SHOW { index.combine(&store.lists())?; tell(Report::Changed(follow()?)); shown = Instant::now() }
        }
        let lists = store.lists_mark();
        if index.note("combined").as_deref() != Some("yes") || index.note("lists").as_ref() != Some(&lists) {
            index.combine(&store.lists())?;
            index.set_note("lists", &lists)?;
            index.set_note("combined", "yes")?;
            tell(Report::Changed(follow()?))
        }
        else {
            // Something may have been starred or saved under an old key since.
            let moved = follow()?;
            if !moved.is_empty() { tell(Report::Changed(moved)) }
        }
        let dated = if index.note("dated").as_deref() == Some("yes") { Ok(()) } else {
            tell(Report::Dating(true));
            let done = date_games(&index, lib, &|| !settled());
            tell(Report::Dating(false));
            done.map(|_| tell(Report::Changed(vec![])))
        };
        let found = intros::find(&index, lib, &|| !settled(), &|| tell(Report::Intros { finding: true }));
        if !matches!(found, Ok(false)) { tell(Report::Intros { finding: false }) }
        let followed = intros::follow_stars(&store, &index);
        if !wanted.is_empty() { tell(Report::Reading(None)) }
        // If it was interrupted, it is tried again later.
        if settled() && lib.connected() { dated?; found?; followed?; }
        Ok(())
    }

    pub fn run(mut self, told: Receiver<Tell>, tell: impl Fn(Report)) {
        loop {
            match told.recv_timeout(LOOK) {
                Ok(Tell::Library(l)) => self.library = Some(l),
                Ok(Tell::Moved { db, index }) => (self.db, self.file) = (db, index),
                Ok(Tell::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Whatever went wrong, such as a full disk, is tried again later.
            if self.refresh(&tell).is_err() { tell(Report::Reading(None)) }
        }
    }
}

/// Changes when Assembly64 installs a collection again. `None` if it has no folder.
pub fn mark(lib: &Library, collection: &str) -> Option<String> {
    let folder = lib.root.join(lib.folders.get(collection)?);
    if !folder.is_dir() { return None }
    let (version, when) = lib.installed(collection).unwrap_or((String::new(), SystemTime::UNIX_EPOCH));
    Some(format!("{version} {} {}", when.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis(), folder.display()))
}

/// Answers only the latest search of each sort, so fast typing never builds a queue.
pub fn answer(mut file: PathBuf, shared: Arc<Shared>, asked: Receiver<Search>, tell: impl Fn(Report)) {
    let mut open: Option<(Index, u64)> = None;
    while let Ok(first) = asked.recv() {
        let mut wanted: Vec<Query> = vec![];
        for s in std::iter::once(first).chain(std::iter::from_fn(|| asked.try_recv().ok())) {
            match s {
                Search::For(q) => { wanted.retain(|w| discriminant(w) != discriminant(&q)); wanted.push(q) }
                Search::Moved(f) => { file = f; open = None }
            }
        }
        for q in wanted {
            let now = shared.remade.load(SeqCst);
            if open.as_ref().is_none_or(|o| o.1 != now) { open = look_at(&file).map(|i| (i, now)) }
            let found = open.as_ref().and_then(|(i, _)| i.look(&q).ok());
            if found.is_none() { open = None }
            tell(Report::Found(q, found.unwrap_or_default()))
        }
    }
}
fn look_at(file: &Path) -> Option<Index> { if file.is_file() { Index::look_at(file).ok() } else { None } }
