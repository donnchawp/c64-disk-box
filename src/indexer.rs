//! Keeps the index up to date and answers searches, each in its own thread.
use crate::{dates::date_games, folders, gamebase::{self, inside, Game, GamePage}, intros, index::{Found, Index, Query}, library::{Library, GAMES}, matching::{Chosen, Matched}, model::Release, shelf, store::Store};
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
    /// Whether GameBase is being read, and whether what it says may have changed.
    /// `note` is for the person, or `None` if there is nothing new to say.
    GameBase { reading: bool, changed: bool, note: Option<String> },
    Games(Vec<(AskGame, Option<Matched>, Glance)>),
    /// A game's page, or the games it could be about. They are `sure` if its files say it is one of them.
    Page { of: PageOf, page: Option<Box<GamePage>>, choices: Vec<Candidate>, sure: bool },
}

/// A tile whose game isn't known yet. `every` is for one that stands for several versions.
#[derive(Clone, Debug, PartialEq)]
pub struct AskGame { pub tile: String, pub release: Release, pub every: bool, pub chosen: Option<Chosen>, /** If it is known already. */ pub game: Option<u32>, pub reading: u64 }
/// What there is to show about a game beside its name, or the games it could be and how many more.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glance { pub about: String, /** Names and paths. */ pub covers: Vec<(String, PathBuf)>, pub games: Vec<Candidate>, pub more: usize }
#[derive(Clone, Debug, PartialEq)]
pub enum PageOf { Game(u32), Several { release: Box<Release>, every: bool } }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidate { pub id: u32, pub name: String, /** What tells it from the others. */ pub about: String, pub shot: Option<PathBuf> }

pub enum Tell { /** Look for changes now. */ Look, Library(Library), Moved { db: PathBuf, index: PathBuf } }
pub enum Search { For(Query), Moved(PathBuf), Games { dir: PathBuf, asked: Vec<AskGame> }, /** `dir` is GameBase's folder. */ Page { dir: PathBuf, of: PageOf } }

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
        let Some(lib) = self.library.as_ref().filter(|l| l.connected() && settled()) else {
            tell(Report::GameBase { reading: false, changed: false, note: None });
            return Ok(())
        };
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
        let dir: Option<PathBuf> = store.get("settings", "gamebase");
        let gamebase = gamebase::refresh(&index, lib, dir.as_deref(), &|| !settled(), &|| tell(Report::GameBase { reading: true, changed: false, note: None }));
        let note = match &gamebase {
            // It was only told to stop, and will carry on.
            Err(e) if settled() && lib.connected() && dir.as_ref().is_some_and(|d| d.is_dir()) => format!("GameBase couldn't be read: {e}"),
            _ => dir.as_deref().map(gamebase::note).unwrap_or_default(),
        };
        tell(Report::GameBase { reading: false, changed: matches!(gamebase, Ok(true)), note: Some(note) });
        if !wanted.is_empty() { tell(Report::Reading(None)) }
        // If it was interrupted, it is tried again later.
        if settled() && lib.connected() { dated?; found?; followed?; gamebase?; }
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
    // It was once read with games that can't be run, so it has to be read again.
    let again = if collection == folders::ONELOAD { " 2" } else { "" };
    Some(format!("{version} {} {}{again}", when.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis(), folder.display()))
}

/// Answers only the latest search of each sort, so fast typing never builds a queue.
pub fn answer(mut file: PathBuf, shared: Arc<Shared>, asked: Receiver<Search>, tell: impl Fn(Report)) {
    let mut open: Option<(Index, u64)> = None;
    while let Ok(first) = asked.recv() {
        let mut wanted: Vec<Query> = vec![];
        let (mut games, mut page) = (None::<(PathBuf, Vec<AskGame>)>, None);
        for s in std::iter::once(first).chain(std::iter::from_fn(|| asked.try_recv().ok())) {
            match s {
                Search::For(q) => { wanted.retain(|w| discriminant(w) != discriminant(&q)); wanted.push(q) }
                Search::Moved(f) => { file = f; open = None }
                Search::Games { dir, asked } => { let all = games.get_or_insert_default(); all.0 = dir; all.1.extend(asked) }
                Search::Page { dir, of } => page = Some((dir, of)),
            }
        }
        let latest = |open: &mut Option<(Index, u64)>| {
            let now = shared.remade.load(SeqCst);
            if open.as_ref().is_none_or(|o| o.1 != now) { *open = look_at(&file).map(|i| (i, now)) }
        };
        for q in wanted {
            latest(&mut open);
            let found = open.as_ref().and_then(|(i, _)| i.look(&q).ok());
            if found.is_none() { open = None }
            tell(Report::Found(q, found.unwrap_or_default()))
        }
        latest(&mut open);
        let index = open.as_ref().map(|o| &o.0);
        if let Some((dir, of)) = page { tell(find_page(index, &dir, of)) }
        if let Some((dir, games)) = games {
            tell(Report::Games(games.into_iter().map(|a| {
                let m = index.and_then(|i| match a.game { Some(id) => i.this(id), None => i.matched(&a.release, a.every, a.chosen.as_ref()) });
                let g = index.zip(m.as_ref()).map(|(i, m)| glance(i, &dir, m)).unwrap_or_default();
                (a, m, g)
            }).collect()))
        }
    }
}
/// How many games or covers fit beside a name.
const BESIDE: usize = 3;
fn glance(i: &Index, dir: &Path, m: &Matched) -> Glance {
    match m {
        Matched::One { id, .. } => {
            // The language tells apart versions such as Elite's.
            let language = |l: String| if i.sole(*id).is_some() { String::new() } else { l };
            let about = i.game(*id).map(|g| [g.publisher, if g.year > 0 { g.year.to_string() } else { String::new() }, language(g.language), g.genre].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
            Glance { about: about.unwrap_or_default(), covers: i.covers(*id, BESIDE).into_iter().map(|(n, p)| (n, dir.join("Extras").join(p))).collect(), ..Default::default() }
        }
        Matched::Several { ids, .. } => {
            let mut games = candidates(dir, ids.iter().filter_map(|id| i.game(*id)).collect());
            let more = games.len().saturating_sub(BESIDE);
            games.truncate(BESIDE);
            Glance { games, more, ..Default::default() }
        }
    }
}
fn find_page(index: Option<&Index>, dir: &Path, of: PageOf) -> Report {
    let (mut page, mut choices, mut certain) = (None, vec![], false);
    match (index, &of) {
        (Some(i), PageOf::Game(id)) => page = i.page(dir, *id).map(Box::new),
        // As if none had been right, so that all of them are there.
        (Some(i), PageOf::Several { release, every }) => if let Some(Matched::Several { ids, sure }) = i.matched(release, *every, Some(&Chosen::default())) {
            certain = sure;
            choices = candidates(dir, ids.into_iter().filter_map(|id| i.game(id)).collect())
        }
        _ => {}
    }
    Report::Page { of, page, choices, sure: certain }
}
/// Describes each game by who published it and when, and by as much more as it takes to tell them apart.
fn candidates(dir: &Path, games: Vec<Game>) -> Vec<Candidate> {
    let mut said: Vec<Vec<String>> = games.iter().map(|g| vec![g.publisher.clone(), if g.year > 0 { g.year.to_string() } else { String::new() }]).collect();
    let more: [fn(&Game) -> &String; 3] = [|g| &g.language, |g| &g.programmer, |g| &g.version];
    for (n, more) in more.into_iter().enumerate() {
        // The language always matters if there is a choice of them.
        let helps = (0..games.len()).any(|a| (0..a).any(|b| more(&games[a]) != more(&games[b]) && (n == 0 || (&games[a].name, &said[a]) == (&games[b].name, &said[b]))));
        if helps { for (s, g) in said.iter_mut().zip(&games) { s.push(more(g).clone()) } }
    }
    games.into_iter().zip(said).map(|(g, s)| {
        let about = s.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        Candidate { id: g.id, name: g.name, about, shot: inside(&g.shot).map(|p| dir.join("Screenshots").join(p)) }
    }).collect()
}
fn look_at(file: &Path) -> Option<Index> { if file.is_file() { Index::look_at(file).ok() } else { None } }
