//! Reads a GameBase64 collection, for what it knows about games. Never writes to it.
use crate::{index::{plain, Index}, matching::title, model::Release, sides::extension};
use anyhow::{bail, Context, Result};
use regex::Regex;
use rusqlite::{params, types::ValueRef, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior::Immediate};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Component, Path, PathBuf}, sync::LazyLock, time::SystemTime};

/// What GameBase says about a game. Anything it doesn't know is empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Game { pub id: u32, pub name: String, pub year: i32, pub publisher: String, pub programmer: String, pub artist: String, pub musician: String, pub language: String, pub genre: String, pub players: String, pub control: String, /** Of GameBase's own copy. */ pub video: String, pub version: String, pub notes: String, pub shot: String, near: Vec<u32> }
/// Something that comes with a game, and how to look at it.
#[derive(Clone, Debug, PartialEq)]
pub enum Look { Picture(PathBuf), Document(PathBuf), Link(String) }
#[derive(Clone, Debug, PartialEq)]
pub struct Extra { pub name: String, pub look: Look }
/// Everything on a game's page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GamePage { pub game: Game, pub connected: bool, pub shots: Vec<PathBuf>, pub extras: Vec<Extra>, /** The game before, the one after and a related one, if the library has them. */ pub near: Vec<(u32, String)>, /** GameBase's own first. */ pub versions: Vec<Release>, /** The files that are this game, in GameBase's folder. */ pub files: Vec<String> }

/// Tables in the index. Everything in them can be read again.
pub const TABLES: &str = "CREATE TABLE IF NOT EXISTS gb_games(id INTEGER PRIMARY KEY, title TEXT, stem TEXT, zip TEXT, name TEXT, shot TEXT, about TEXT);
    CREATE INDEX IF NOT EXISTS gb_by_title ON gb_games(title);
    CREATE INDEX IF NOT EXISTS gb_by_shot ON gb_games(shot COLLATE NOCASE);
    CREATE TABLE IF NOT EXISTS gb_extras(game INTEGER, n INTEGER, name TEXT, path TEXT, PRIMARY KEY(game, n)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS gb_credits(plain TEXT, role INTEGER, name TEXT, game INTEGER);
    CREATE TABLE IF NOT EXISTS gb_files(path TEXT, file TEXT, game INTEGER, PRIMARY KEY(path, file, game)) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS gb_files_of ON gb_files(game);
    CREATE TABLE IF NOT EXISTS gb_zips(game INTEGER, name TEXT, size INTEGER, crc INTEGER);
    CREATE INDEX IF NOT EXISTS gb_zips_of ON gb_zips(game);";
const EMPTY: &str = "DELETE FROM gb_games; DELETE FROM gb_extras; DELETE FROM gb_credits; DELETE FROM gb_files; DELETE FROM gb_zips; DELETE FROM notes WHERE name IN ('gb read', 'gb matched');";

/// The people in "A, B & C".
pub fn people(names: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names.split(" & ").flat_map(|n| n.split(", ")).map(str::trim).filter(|n| !n.is_empty()) {
        // "Somebody, Inc." is one name.
        match out.last_mut().filter(|_| ["Inc.", "Inc", "Ltd.", "Ltd", "Jr.", "Jr", "Co."].contains(&n)) { Some(l) => { l.push_str(", "); l.push_str(n) } None => out.push(n.into()) }
    }
    out
}
/// How a game's makers are listed, in the order of `gb_credits.role`.
const ROLES: [&str; 4] = ["Published by", "Code by", "Music by", "Graphics by"];

impl Look {
    /// `None` for programs, unknown kinds of file and anything outside the folder.
    pub fn of(path: &str) -> Option<Look> {
        let lower = path.to_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") { return Some(Look::Link(path.into())) }
        if lower.starts_with("www.") { return Some(Look::Link(format!("https://{path}"))) }
        let p = inside(path)?;
        match extension(&p).as_str() {
            "jpg" | "jpeg" | "png" | "gif" => Some(Look::Picture(p)),
            "pdf" | "txt" | "rtf" | "doc" => Some(Look::Document(p)),
            _ => None,
        }
    }
}
/// A path as GameBase writes it, unless it leads outside the folder.
pub fn inside(path: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path.replace('\\', "/"));
    (!path.is_empty() && !path.contains(':') && p.components().all(|c| matches!(c, Component::Normal(_)))).then_some(p)
}

/// The database in a GameBase folder, or what is wrong with the folder.
pub fn check(dir: &Path) -> Result<PathBuf> {
    let db = database(dir)?;
    if !dir.join("Screenshots").is_dir() { bail!("There is no Screenshots folder beside the database.") }
    let games = |t: &str| look_at(&db)?.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0));
    if ["Games", "Extras", "Publishers"].iter().any(|t| games(t).is_err()) { bail!("{} isn't a GameBase database.", db.file_name().unwrap_or_default().to_string_lossy()) }
    Ok(db)
}
fn database(dir: &Path) -> Result<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).context("That folder can't be read.")?.flatten().map(|e| e.path()).filter(|p| extension(p) == "sqlitedb" && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    Ok(match (all.pop(), all.is_empty()) { (Some(db), true) => db, (None, _) => bail!("There is no GameBase database in that folder. Choose the one with a .sqlitedb file in it."), _ => bail!("There is more than one .sqlitedb file in that folder.") })
}
/// What a person should know about the folder, if anything.
pub fn note(dir: &Path) -> String {
    if !dir.is_dir() { return "That folder isn't there now. If it is on a drive, connect it to see its pictures.".into() }
    let lacks: Vec<&str> = ["Extras", "Games"].into_iter().filter(|d| !dir.join(d).is_dir()).collect();
    if lacks.is_empty() { return String::new() }
    format!("There is no {} folder in it, so {}.", lacks.join(" or "), if lacks.contains(&"Extras") { "covers, adverts and manuals are missing" } else { "some games can't be told apart" })
}

/// Opened as something that never changes, so that SQLite leaves nothing beside it.
fn look_at(db: &Path) -> rusqlite::Result<Connection> {
    let path = db.to_string_lossy().replace('\\', "/");
    let safe: String = path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.:".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Connection::open_with_flags(format!("file://{}{safe}?immutable=1", if path.starts_with('/') { "" } else { "/" }), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)
}

/// Reads GameBase if it has changed, and matches it to the library if either has. Says whether anything is different.
pub fn refresh(i: &Index, lib: &crate::library::Library, dir: Option<&Path>, stop: &dyn Fn() -> bool, working: &dyn Fn()) -> Result<bool> {
    let Some(dir) = dir else {
        if i.note("gb read").is_none() { return Ok(false) }
        i.0.execute_batch(&format!("BEGIN IMMEDIATE; {EMPTY} COMMIT;"))?;
        return Ok(true)
    };
    // Its drive may be unplugged. What was read is still true.
    let Ok(db) = database(dir) else { return Ok(false) };
    let about = db.metadata()?;
    let changed = about.modified()?.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    // The number goes up when more is taken from it.
    let now = format!("2 {} {} {changed}", db.display(), about.len());
    let mut new = false;
    if i.note("gb read").as_ref() != Some(&now) {
        working();
        read(dir, i, stop)?;
        i.set_note("gb read", &now)?;
        new = true
    }
    // The games in the zips may only have arrived now.
    let games = format!("{now} {} {}", dir.join("Games").is_dir(), crate::indexer::mark(lib, crate::matching::GAMEBASE).unwrap_or_default());
    if i.note("gb matched").as_ref() != Some(&games) {
        working();
        crate::matching::find(i, lib, dir, stop)?;
        i.set_note("gb matched", &games)?;
        new = true
    }
    Ok(new)
}

/// GameBase writes text the way old Windows did.
fn text(v: ValueRef) -> String {
    const HIGH: [char; 32] = ['€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ'];
    let b = match v { ValueRef::Text(b) => b, ValueRef::Integer(n) => return n.to_string(), _ => return String::new() };
    let s = std::str::from_utf8(b).map(String::from).unwrap_or_else(|_| b.iter().map(|b| match b { 0x80..=0x9f => HIGH[*b as usize - 0x80], b => *b as char }).collect());
    s.replace("\r\n", "\n").trim().into()
}
/// A name, or nothing if it only says that it isn't known.
fn known(name: String) -> String {
    let n = name.trim_start_matches("(Unknown) & ").trim_start_matches("(Unknown), ");
    if ["(Unknown)", "(None)", "(No Text)", "(Not Published)"].contains(&n) { String::new() } else { n.into() }
}
fn players(from: i64, to: i64, together: bool) -> String {
    let n = match (from, to) {
        (i64::MIN..0, _) | (_, i64::MIN..=0) => return String::new(),
        (1, 1) => return "1 player".into(),
        (0, b) => format!("Up to {b} players"),
        (a, 99..) => format!("{a} or more players"),
        (a, b) if a == b => format!("{a} players"),
        (a, b) if a + 1 == b => format!("{a} or {b} players"),
        (a, b) => format!("{a} to {b} players"),
    };
    n + if together { ", together" } else { "" }
}
fn control(n: i64) -> &'static str {
    match n { 0 => "Joystick in port 2", 1 => "Joystick in port 1", 2 => "Keyboard", 3 => "Paddle in port 2", 4 => "Paddle in port 1", 5 => "Mouse", 6 => "Light pen", 7 => "Koala pad", 8 => "Light gun", _ => "" }
}

/// Copies everything the app uses into the index.
pub fn read(dir: &Path, i: &Index, stop: &dyn Fn() -> bool) -> Result<()> {
    // The file in a zip is named before the game's number.
    static STEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)([^\\/]+)_\d+_\d+\.zip$").unwrap());
    let gb = look_at(&check(dir)?)?;
    let t = Transaction::new_unchecked(&i.0, Immediate)?;
    t.execute_batch(EMPTY)?;
    let mut put = t.prepare("INSERT OR REPLACE INTO gb_games VALUES(?, ?, ?, ?, ?, ?, ?)")?;
    let mut credit = t.prepare("INSERT INTO gb_credits VALUES(?, ?, ?, ?)")?;
    let mut q = gb.prepare("SELECT g.GA_Id, g.Name, y.Year, p.Publisher, c.Programmer, a.Artist, m.Musician, l.Language, n.Genre, o.ParentGenre, g.PlayersFrom, g.PlayersTo, g.PlayersSim, g.Control, g.V_PalNTSC, g.V_Comment, g.Comment, g.MemoText, g.ScrnshotFilename, g.Filename, g.Prequel, g.Sequel, g.Related
        FROM Games g LEFT JOIN Years y ON y.YE_Id = g.YE_Id LEFT JOIN Publishers p ON p.PU_Id = g.PU_Id LEFT JOIN Programmers c ON c.PR_Id = g.PR_Id LEFT JOIN Artists a ON a.AR_Id = g.AR_Id
        LEFT JOIN Musicians m ON m.MU_Id = g.MU_Id LEFT JOIN Languages l ON l.LA_Id = g.LA_Id LEFT JOIN Genres n ON n.GE_Id = g.GE_Id LEFT JOIN PGenres o ON o.PG_Id = n.PG_Id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        if stop() { bail!("interrupted") }
        let s = |n: usize| -> Result<String> { Ok(text(r.get_ref(n)?)) };
        let n = |c: usize| -> Result<i64> { Ok(match r.get_ref(c)? { ValueRef::Integer(n) => n, _ => 0 }) };
        let Some(id) = u32::try_from(n(0)?).ok().filter(|id| *id > 0) else { continue };
        let (genre, kind) = (s(8)?, s(9)?);
        let plain_genre = genre == "Miscellaneous" || genre.starts_with('[');
        let notes: Vec<String> = [s(16)?, s(17)?].into_iter().filter(|n| !n.is_empty()).collect();
        let g = Game {
            id, name: s(1)?, publisher: known(s(3)?), programmer: known(s(4)?), artist: known(s(5)?), musician: known(s(6)?), language: known(s(7)?),
            // Above these are GameBase's marks for "19??" and the like.
            year: i32::try_from(n(2)?).ok().filter(|y| (1970..2100).contains(y)).unwrap_or(0),
            genre: match (plain_genre || genre.is_empty(), kind.is_empty()) { (true, _) => kind, (false, true) => genre, _ => format!("{kind}, {genre}") },
            players: players(n(10)?, n(11)?, n(12)? != 0), control: control(n(13)?).into(),
            video: match n(14)? { 1 => "PAL and NTSC", 2 => "NTSC", _ => "PAL" }.into(), version: s(15)?, notes: notes.join("\n\n"), shot: s(18)?,
            near: [n(20)?, n(21)?, n(22)?].into_iter().filter_map(|n| u32::try_from(n).ok()).filter(|n| *n > 0).collect(),
        };
        let zip = s(19)?;
        let stem = STEM.captures(&zip).map(|c| c[1].to_lowercase());
        for (role, name) in [&g.publisher, &g.programmer, &g.musician, &g.artist].into_iter().enumerate().filter(|(_, n)| !n.is_empty()) { credit.execute(params![plain(name), role as i64, name, id])?; }
        put.execute(params![id, title(&g.name), stem, zip, g.name, g.shot, serde_json::to_string(&g)?])?;
    }
    drop((put, credit));
    let mut put = t.prepare("INSERT OR REPLACE INTO gb_extras VALUES(?, ?, ?, ?)")?;
    let mut q = gb.prepare("SELECT GA_Id, Name, Path FROM Extras ORDER BY GA_Id, DisplayOrder, rowid")?;
    let mut rows = q.query([])?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        let (path, name, ValueRef::Integer(game)) = (text(r.get_ref(2)?), text(r.get_ref(1)?), r.get_ref(0)?) else { continue };
        if Look::of(&path).is_none() { continue }
        count += 1;
        put.execute(params![game, count, if name.is_empty() { "Extra" } else { &name }, path])?;
    }
    drop(put);
    Ok(t.commit()?)
}

impl Index {
    pub fn game(&self, id: u32) -> Option<Game> {
        let j: String = self.0.query_row("SELECT about FROM gb_games WHERE id = ?", [id], |r| r.get(0)).optional().ok()??;
        serde_json::from_str(&j).ok()
    }

    /// Everything about a game. `dir` is GameBase's folder, which may be on a drive that isn't connected.
    pub fn page(&self, dir: &Path, id: u32) -> Option<GamePage> {
        let game = self.game(id)?;
        let connected = dir.join("Screenshots").is_dir();
        let all: Vec<(String, String)> = self.0.prepare("SELECT name, path FROM gb_extras WHERE game = ? ORDER BY n").ok()?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).ok()?.flatten().collect();
        let at = dir.join("Extras");
        let extras = all.into_iter().filter_map(|(name, path)| {
            let look = match Look::of(&path)? { Look::Picture(p) => Look::Picture(at.join(p)), Look::Document(p) => Look::Document(at.join(p)), l => l };
            if let Look::Picture(p) | Look::Document(p) = &look { if !p.is_file() { return None } }
            Some(Extra { name, look })
        }).collect();
        let near = game.near.iter().filter(|n| self.has_game(**n)).filter_map(|n| Some((*n, self.game(*n)?.name))).collect();
        let files = self.game_files(id).unwrap_or_default().into_iter().map(|f| f.1).collect();
        Some(GamePage { shots: self.shots(dir, &game.shot), connected, extras, near, versions: self.versions_of(id).unwrap_or_default(), files, game })
    }

    /// Pictures of a game's box and its adverts, up to `most`: one of each first, and boxes it shared with other games last.
    pub(crate) fn covers(&self, id: u32, most: usize) -> Vec<(String, PathBuf)> {
        let all: Vec<(String, String)> = self.0.prepare_cached("SELECT name, path FROM gb_extras WHERE game = ? ORDER BY n").and_then(|mut q| Ok(q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.flatten().collect())).unwrap_or_default();
        let (mut boxes, mut adverts) = (0, 0);
        let mut all: Vec<_> = all.into_iter().filter_map(|(name, path)| {
            let Some(Look::Picture(p)) = Look::of(&path) else { return None };
            let turn = match path.to_lowercase() {
                p if p.starts_with("cover\\_\\") => 1000,
                p if p.starts_with("cover\\") => { boxes += 2; boxes - 2 }
                p if p.starts_with("adverts\\") => { adverts += 2; adverts - 1 }
                _ => return None,
            };
            Some((turn, name, p))
        }).collect();
        all.sort_by_key(|a| a.0);
        all.into_iter().take(most).map(|(_, name, p)| (name, p)).collect()
    }

    /// A game's screenshots. Only the first is named, and the others are numbered after it.
    fn shots(&self, dir: &Path, shot: &str) -> Vec<PathBuf> {
        let there = |s: &str| inside(s).map(|p| dir.join("Screenshots").join(p)).filter(|p| p.is_file());
        let Some(first) = there(shot) else { return vec![] };
        let (stem, end) = shot.rsplit_once('.').unwrap_or((shot, ""));
        let mut all = vec![first];
        all.extend((1..20).map(|n| format!("{stem}_{n}.{end}")).map_while(|s| {
            // Another game may have the number as part of its own name.
            let taken = self.0.query_row("SELECT 1 FROM gb_games WHERE shot = ? COLLATE NOCASE", [&s], |_| Ok(())).is_ok();
            there(&s).filter(|_| !taken)
        }));
        all
    }

    /// Games by exactly this person or publisher, and which it was. Only ones in the library.
    pub(crate) fn made_by_name(&self, name: &str) -> Result<Vec<(u32, String)>> {
        let mut q = self.0.prepare("SELECT game, role, name FROM gb_credits WHERE instr(name, ?) > 0 ORDER BY role, name, game")?;
        let all: Vec<(u32, i64, String)> = q.query_map([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.flatten().collect();
        let mut seen = std::collections::HashSet::new();
        Ok(all.into_iter().filter(|(g, _, n)| (n == name || people(n).iter().any(|p| p == name)) && self.has_game(*g) && seen.insert(*g)).map(|(g, role, n)| (g, format!("{} {n}", ROLES[role as usize]))).collect())
    }
    /// Games whose makers or publisher have all of these words in their name, and which it was. Only ones in the library, up to `most`.
    pub(crate) fn made_by(&self, words: &[&str], most: usize) -> Result<Vec<(u32, String)>> {
        let wanted: Vec<String> = (1..=words.len()).map(|n| format!("instr(' ' || plain, ' ' || ?{n})")).collect();
        let mut q = self.0.prepare(&format!("SELECT game, min(role), name FROM gb_credits WHERE {} GROUP BY game ORDER BY plain <> ?{}, min(role), name, game", wanted.join(" AND "), words.len() + 1))?;
        let whole = words.join(" ");
        let all: Vec<(u32, usize, String)> = q.query_map(rusqlite::params_from_iter(words.iter().copied().chain([whole.as_str()])), |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?)))?.flatten().collect();
        Ok(all.into_iter().filter(|g| self.has_game(g.0)).take(most).map(|(g, role, name)| (g, format!("{} {name}", ROLES[role]))).collect())
    }
}
