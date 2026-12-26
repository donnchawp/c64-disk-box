//! A searchable list of everything in the library. It can always be made again, so it has its own file.
use crate::{discs::title_key, folders::{is_top, short, Copy}, model::{Entry, Kind, Release}, store::version_number};
use anyhow::{Context, Result};
use rusqlite::{params, params_from_iter, types::Value, Connection, OpenFlags, OptionalExtension};
use std::{collections::{HashMap, HashSet}, fs, path::Path, time::Duration};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub struct Index(Connection);

/// Change this when what is stored changes, and the index will be made again.
const FORMAT: u32 = 2;
/// Items shown at once.
pub const MOST: usize = 200;
/// Groups shown above them.
const MOST_GROUPS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    Text { text: String, kind: Option<Kind> },
    /// Everything by a group.
    Group { name: String, kind: Option<Kind> },
    /// Every version of a game.
    Versions(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group { pub name: String, pub releases: usize }

/// A release, or several versions of a game.
#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub release: Release, pub versions: usize, /** For finding the other versions. */ pub family: String }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found { pub groups: Vec<Group>, pub all_groups: usize, pub items: Vec<Item>, pub all_items: usize, /** Nothing much matched, so these are guesses. */ pub close: Vec<Item>, pub close_groups: Vec<Group> }

/// Simplifies a name for comparing. "+2D" survives, because it tells one crack from another.
pub fn plain(name: &str) -> String {
    let s: String = name.nfkd().filter(|c| !is_combining_mark(*c) && !"'’`".contains(*c)).flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() || c == '+' { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Index {
    /// Opens the index, starting again if it is damaged or from another version of the app.
    pub fn open(file: &Path) -> Result<Index> { Ok(Index::open_or_remake(file)?.0) }
    /// Also says whether it had to start again.
    pub fn open_or_remake(file: &Path) -> Result<(Index, bool)> {
        use rusqlite::ErrorCode::*;
        if let Some(d) = file.parent() { fs::create_dir_all(d)? }
        let e = match Index::prepare(file) { Ok(i) => return Ok((i, false)), Err(e) => e };
        // Being in use or out of space says nothing about what is in it.
        let passing = e.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code()).is_some_and(|c| matches!(c, DatabaseBusy | DatabaseLocked | DiskFull | CannotOpen | SystemIoFailure | PermissionDenied | ReadOnly | OutOfMemory));
        if passing { return Err(e) }
        Index::delete(file);
        Ok((Index::prepare(file)?, true))
    }
    pub fn delete(file: &Path) {
        for end in ["", "-wal", "-shm", "-journal"] { let _ = fs::remove_file(format!("{}{end}", file.display())); }
    }
    /// For searching while something else writes. Fails if there is no index yet.
    pub fn look_at(file: &Path) -> Result<Index> {
        let c = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        c.busy_timeout(Duration::from_secs(5))?;
        let format: u32 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if format != FORMAT { anyhow::bail!("made by another version") }
        Ok(Index(c))
    }

    fn prepare(file: &Path) -> Result<Index> {
        let c = Connection::open(file)?;
        c.busy_timeout(Duration::from_secs(5))?;
        let format: u32 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let used: bool = c.query_row("SELECT count(*) > 0 FROM sqlite_master", [], |r| r.get(0))?;
        if used && format != FORMAT { anyhow::bail!("made by another version") }
        // Searches carry on while a collection is being written.
        c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        c.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY;")?;
        if used { c.query_row("SELECT count(*) FROM sources", [], |_| Ok(()))?; return Ok(Index(c)) }
        c.execute_batch(&format!("BEGIN;
            CREATE TABLE IF NOT EXISTS sources(collection TEXT PRIMARY KEY, mark TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS notes(name TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS copies(collection TEXT, path TEXT, kind INTEGER, name TEXT, grp TEXT, year INTEGER, plain TEXT, plain_grp TEXT, titled INTEGER, top INTEGER, family TEXT, short TEXT);
            CREATE INDEX IF NOT EXISTS copies_of ON copies(collection);
            CREATE TABLE IF NOT EXISTS releases(key TEXT, kind INTEGER, name TEXT, grp TEXT, year INTEGER, id INTEGER, plain TEXT, plain_grp TEXT, family TEXT, places TEXT);
            CREATE INDEX IF NOT EXISTS by_plain ON releases(plain);
            CREATE INDEX IF NOT EXISTS by_group ON releases(plain_grp);
            CREATE INDEX IF NOT EXISTS by_family ON releases(family);
            CREATE TABLE IF NOT EXISTS groups(plain TEXT PRIMARY KEY, name TEXT, n INTEGER);
            CREATE TABLE IF NOT EXISTS credits(plain TEXT, release INTEGER, name TEXT, PRIMARY KEY(plain, release)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS keys(collection TEXT, short TEXT, key TEXT, PRIMARY KEY(collection, short)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS renamed(old TEXT PRIMARY KEY, new TEXT);
            CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(t, content='', tokenize='trigram');
            PRAGMA user_version={FORMAT};
            COMMIT;"))?;
        Ok(Index(c))
    }

    pub fn copy_to(&self, file: &Path) -> Result<()> {
        self.0.execute("VACUUM INTO ?", [file.to_str().context("this folder's name can't be used")?])?;
        Ok(())
    }

    // Filling it

    /// The version of each collection that was read.
    pub fn marks(&self) -> HashMap<String, String> {
        let Ok(mut q) = self.0.prepare("SELECT collection, mark FROM sources") else { return HashMap::new() };
        let m = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).into_iter().flatten().flatten().collect();
        m
    }
    pub fn note(&self, name: &str) -> Option<String> { self.0.query_row("SELECT value FROM notes WHERE name = ?", [name], |r| r.get(0)).optional().ok()? }
    pub fn set_note(&self, name: &str, value: &str) -> Result<()> { self.0.execute("INSERT OR REPLACE INTO notes VALUES(?, ?)", [name, value])?; Ok(()) }

    /// Replaces everything from one collection. Searches don't change until `combine`.
    pub fn replace(&self, collection: &str, mark: &str, copies: &[Copy]) -> Result<()> {
        let t = self.0.unchecked_transaction()?;
        t.execute("DELETE FROM copies WHERE collection = ?", [collection])?;
        {
            let kind = Kind::of_collection(collection);
            let mut q = t.prepare("INSERT INTO copies VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
            for c in copies {
                let name = c.title.as_deref().unwrap_or(&c.label);
                q.execute(params![collection, c.path, kind as i64, name, c.group, c.year, plain_or(name), c.group.as_deref().map(plain_or), c.title.is_some(), is_top(collection), family(kind, name), short(collection, &c.path)])?;
            }
        }
        t.execute("INSERT OR REPLACE INTO sources VALUES(?, ?)", [collection, mark])?;
        Ok(t.commit()?)
    }
    pub fn forget(&self, collection: &str) -> Result<()> {
        let t = self.0.unchecked_transaction()?;
        t.execute("DELETE FROM copies WHERE collection = ?", [collection])?;
        t.execute("DELETE FROM sources WHERE collection = ?", [collection])?;
        Ok(t.commit()?)
    }

    /// Puts copies of the same release together, in one step. `lists` are the update lists, which know CSDb's numbers.
    pub fn combine(&self, lists: &[Entry]) -> Result<()> {
        self.0.execute_batch("DROP TABLE IF EXISTS temp.lists; DROP TABLE IF EXISTS temp.c;
            CREATE TEMP TABLE lists(collection TEXT, path TEXT, kind INTEGER, name TEXT, grp TEXT, year INTEGER, id INTEGER, plain TEXT, plain_grp TEXT, family TEXT, PRIMARY KEY(collection, path));")?;
        {
            // Two numbers for one folder means it isn't clear which it is, except that a newer list wins.
            let mut at: HashMap<(&str, String), Vec<&Entry>> = HashMap::new();
            // Intros share a folder with others by the same group.
            for e in lists.iter().filter(|e| !e.collection.ends_with("intros")) {
                let s = short(&e.collection, &e.path);
                if s != e.path { at.entry((&e.collection, e.path.clone())).or_default().push(e) }
                at.entry((&e.collection, s)).or_default().push(e)
            }
            let t = self.0.unchecked_transaction()?;
            let mut q = t.prepare("INSERT INTO temp.lists VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
            for ((collection, path), found) in at {
                let Some(newest) = found.iter().map(|e| version_number(&e.version)).max() else { continue };
                let now: Vec<&&Entry> = found.iter().filter(|e| version_number(&e.version) == newest).collect();
                let mut e = now[0];
                if now.iter().any(|e| e.id != now[0].id) {
                    // Unless it was clear before.
                    let had: Option<String> = t.query_row("SELECT key FROM keys WHERE collection = ? AND short = ?", [collection, &short(collection, &path)], |r| r.get(0)).optional()?;
                    let Some(same) = now.iter().find(|e| e.id.is_some() && e.id.map(|i| i.to_string()) == had) else { continue };
                    e = same
                }
                let kind = Kind::of_collection(collection);
                let group = Some(e.group.as_str()).filter(|g| !g.is_empty());
                q.execute(params![collection, path, kind as i64, e.name, group, e.year, e.id, plain_or(&e.name), group.map(plain_or), family(kind, &e.name)])?;
            }
            drop(q);
            t.commit()?;
        }
        let t = self.0.unchecked_transaction()?;
        t.execute_batch(COMBINE)?;
        t.commit()?;
        self.0.execute_batch("DROP TABLE temp.lists; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// The key a release has now, if it has changed since it was known by this one.
    pub fn new_key(&self, old: &str) -> Option<String> { self.0.query_row("SELECT new FROM renamed WHERE old = ?", [old], |r| r.get(0)).optional().ok()? }
    pub fn count(&self) -> usize { self.0.query_row("SELECT count(*) FROM releases", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize }

    // Looking

    pub fn look(&self, q: &Query) -> Result<Found> {
        match q {
            Query::Text { text, kind } => self.search(&plain(text), *kind),
            Query::Group { name, kind } => {
                let (items, all_items) = self.items("r.rowid IN (SELECT release FROM credits WHERE plain = ?1)", vec![plain_or(name).into()], "0", *kind, usize::MAX, false)?;
                Ok(Found { items, all_items, ..Default::default() })
            }
            Query::Versions(family) => {
                let (items, all_items) = self.items("r.family = ?1", vec![family.clone().into()], "0", None, usize::MAX, false)?;
                Ok(Found { items, all_items, ..Default::default() })
            }
        }
    }

    fn search(&self, text: &str, kind: Option<Kind>) -> Result<Found> {
        if text.is_empty() { return Ok(Found::default()) }
        let words: Vec<&str> = text.split(' ').collect();
        let (groups, all_groups) = self.groups(text, &words)?;
        let whole: Value = text.to_string().into();
        // The text index only knows runs of three letters.
        let long: Vec<String> = words.iter().filter(|w| w.chars().count() >= 3).map(|w| format!("\"{w}\"")).collect();
        let mut with = vec![whole];
        let mut wanted: Vec<String> = vec![];
        if long.is_empty() { wanted.push("plain >= ?1 AND plain < ?1 || char(1114111)".into()) }
        else { with.push(long.join(" ").into()); wanted.push("r.rowid IN (SELECT rowid FROM words WHERE words MATCH ?2)".into()) }
        let mut named = vec![];
        for w in &words {
            with.push(w.to_string().into());
            let n = with.len();
            if !long.is_empty() { wanted.push(format!("(instr(plain, ?{n}) OR instr(COALESCE(plain_grp, ''), ?{n}))")) }
            named.push(format!("instr(plain, ?{n})"));
        }
        // Things that only match by their group are behind that group.
        wanted.push(format!("({})", named.join(" OR ")));
        let rank = format!("CASE WHEN plain = ?1 THEN 0 WHEN substr(plain, 1, length(?1) + 1) = ?1 || ' ' THEN 1 WHEN substr(plain, 1, length(?1)) = ?1 THEN 2 WHEN {} THEN 3 ELSE 4 END", named.join(" AND "));
        let (items, all_items) = self.items(&wanted.join(" AND "), with, &rank, kind, MOST, true)?;
        let mut found = Found { groups, all_groups, items, all_items, ..Default::default() };
        if all_items + all_groups == 0 && text.chars().count() >= 4 { self.guess(text, kind, &mut found)? }
        Ok(found)
    }

    fn groups(&self, text: &str, words: &[&str]) -> Result<(Vec<Group>, usize)> {
        let has: Vec<String> = (1..=words.len()).map(|n| format!("instr(plain, ?{n})")).collect();
        let mut q = self.0.prepare_cached(&format!("SELECT plain, name, n FROM groups WHERE {}", has.join(" AND ")))?;
        let rows = q.query_map(params_from_iter(words), |r| Ok((r.get::<_, String>(0)?, Group { name: r.get(1)?, releases: r.get::<_, i64>(2)? as usize })))?;
        let mut sorted: Vec<&str> = words.to_vec();
        sorted.sort();
        let mut all: Vec<(u8, usize, Group)> = rows.flatten().filter_map(|(p, g)| {
            let mut own: Vec<&str> = p.split(' ').collect();
            own.sort();
            // Composers are filed by surname, so the order of words doesn't matter.
            let rank = if own == sorted { 0 } else if p.starts_with(text) { 1 } else if words.iter().all(|w| p.split(' ').any(|o| o.starts_with(w))) { 2 } else { 3 };
            // Two letters in the middle of a name would match nearly everything.
            if rank == 3 && words.iter().all(|w| w.chars().count() < 3) { return None }
            Some((rank, usize::MAX - g.releases, g))
        }).collect();
        all.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        let n = all.len();
        Ok((all.into_iter().take(MOST_GROUPS).map(|a| a.2).collect(), n))
    }

    /// Releases passing a test, best first, with versions of a game as one item if wanted.
    fn items(&self, wanted: &str, mut with: Vec<Value>, rank: &str, kind: Option<Kind>, most: usize, folded: bool) -> Result<(Vec<Item>, usize)> {
        let mut only = String::new();
        if let Some(k) = kind { with.push((k as i64).into()); only = format!(" AND kind = ?{}", with.len()) }
        let by = if folded { "family" } else { "rowid" };
        // With one min(), SQLite takes the other columns from the row that has it.
        let sql = format!("SELECT key, kind, name, grp, year, id, places, n, family, count(*) OVER () FROM (
                SELECT r.key, r.kind, r.name, r.grp, r.year, r.id, r.places, r.family, r.plain, count(*) n, min(({rank}) * 1000 + min(length(r.plain), 999)) best
                FROM releases r WHERE {wanted}{only} GROUP BY r.{by})
            ORDER BY {} plain, year LIMIT {}", if folded { "best, kind," } else { "" }, most.min(1 << 30));
        let mut q = self.0.prepare_cached(&sql)?;
        let mut all = 0;
        let mut out = vec![];
        let mut rows = q.query(params_from_iter(with))?;
        while let Some(r) = rows.next()? { all = r.get::<_, i64>(9)? as usize; out.push(item(r)?) }
        Ok((out, all))
    }

    /// Looks for names a few letters away from what was typed.
    fn guess(&self, text: &str, kind: Option<Kind>, found: &mut Found) -> Result<()> {
        let letters: Vec<char> = text.chars().collect();
        let parts: HashSet<String> = letters.windows(3).map(|w| format!("\"{}\"", w.iter().collect::<String>())).collect();
        let any = parts.into_iter().collect::<Vec<_>>().join(" OR ");
        let only = kind.map(|k| format!(" AND kind = {}", k as i64)).unwrap_or_default();
        let mut q = self.0.prepare(&format!("SELECT key, kind, name, grp, year, id, places, 1, family, plain FROM words JOIN releases r ON r.rowid = words.rowid WHERE words MATCH ?{only} ORDER BY words.rank LIMIT 400"))?;
        let mut rows = q.query([any])?;
        let mut close: Vec<(usize, String, Item)> = vec![];
        while let Some(r) = rows.next()? {
            let p: String = r.get(9)?;
            if let Some(d) = near(text, &p) { close.push((d, p, item(r)?)) }
        }
        close.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut seen: HashSet<String> = found.items.iter().map(|i| i.family.clone()).collect();
        found.close = close.into_iter().map(|c| c.2).filter(|i| seen.insert(i.family.clone())).take(20).collect();
        for i in &mut found.close { i.versions = self.0.query_row("SELECT count(*) FROM releases WHERE family = ?", [&i.family], |r| r.get::<_, i64>(0))? as usize }

        let mut q = self.0.prepare("SELECT plain, name, n FROM groups")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, Group { name: r.get(1)?, releases: r.get::<_, i64>(2)? as usize })))?;
        let mut close: Vec<(usize, usize, Group)> = rows.flatten().filter(|(_, g)| !found.groups.contains(g)).filter_map(|(p, g)| Some((near(text, &p)?, usize::MAX - g.releases, g))).collect();
        close.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        found.close_groups = close.into_iter().take(MOST_GROUPS).map(|c| c.2).collect();
        Ok(())
    }
}

fn item(r: &rusqlite::Row) -> Result<Item> {
    let kind = Kind::ALL.get(r.get::<_, i64>(1)? as usize).copied().unwrap_or(Kind::Other);
    let (name, group, year, id): (String, Option<String>, i32, Option<u32>) = (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
    let group = group.unwrap_or_default();
    let places: Vec<(String, String)> = serde_json::from_str(&r.get::<_, String>(6)?)?;
    let entries = places.into_iter().map(|(collection, path)| Entry { version: String::new(), collection, path, id, name: name.clone(), group: group.clone(), year }).collect();
    Ok(Item { release: Release { key: r.get(0)?, id, name, group, year, kind, entries }, versions: r.get::<_, i64>(7)? as usize, family: r.get(8)? })
}

/// Tells releases without a CSDb number apart. The same as `COMBINE` makes.
pub fn name_key(kind: Kind, name: &str, group: &str) -> String { format!("{}|{}|{}", kind as i64, plain_or(name), plain_or(group)) }

/// Names made only of symbols are compared as they are.
fn plain_or(name: &str) -> String { let p = plain(name); if p.is_empty() { name.to_lowercase() } else { p } }

/// The same for every version of a game. Nothing else comes in versions.
fn family(kind: Kind, name: &str) -> Option<String> { (kind == Kind::Game).then(|| format!("game {}", title_key(name))) }

/// How many letters differ, if it is few enough to be a slip.
fn near(text: &str, name: &str) -> Option<usize> {
    let t: Vec<char> = text.chars().collect();
    // Compared with as many of the name's words as were typed.
    let (words, n) = (name.split(' ').collect::<Vec<_>>(), text.split(' ').count());
    words.windows(n.min(words.len())).map(|w| w.join(" ").chars().collect::<Vec<_>>()).filter_map(|w| {
        let most = if t.len() < 6 { 1 } else { t.len().max(w.len()) / 3 };
        if t.len().abs_diff(w.len()) > most { return None }
        let d = distance(&t, &w);
        (d <= most).then_some(d)
    }).min()
}
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let new = (corner + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = row[j + 1];
            row[j + 1] = new;
        }
    }
    row[b.len()]
}

/// Each copy gets the key of its release. If in doubt they stay apart, because a wrong match would hide something.
const COMBINE: &str = "
-- Two folders in one collection with the same name and group are different releases.
CREATE TEMP TABLE clash AS SELECT DISTINCT kind, plain, COALESCE(plain_grp, '') g FROM copies WHERE titled GROUP BY collection, kind, plain, plain_grp HAVING count(*) > 1;
CREATE INDEX temp.clashes ON clash(kind, plain, g);
CREATE TEMP TABLE c AS SELECT c.collection, c.path, c.short, c.kind, c.top,
        COALESCE(l.name, c.name) name, COALESCE(l.grp, c.grp) grp, max(c.year, COALESCE(l.year, 0)) year,
        COALESCE(l.plain, c.plain) plain, COALESCE(l.plain_grp, c.plain_grp) plain_grp, COALESCE(l.family, c.family) family,
        c.titled OR l.name IS NOT NULL titled, l.id id,
        CASE WHEN NOT c.titled OR EXISTS(SELECT 1 FROM clash x WHERE x.kind = c.kind AND x.plain = c.plain AND x.g = COALESCE(c.plain_grp, '')) THEN 0
            WHEN c.plain_grp IS NOT NULL THEN 1 WHEN c.top THEN 2 ELSE 0 END sure,
        CAST(NULL AS TEXT) old, CAST(NULL AS TEXT) key
    FROM copies c LEFT JOIN temp.lists l ON l.collection = c.collection AND l.path = c.path;
UPDATE c SET old = CASE sure WHEN 1 THEN kind || '|' || plain || '|' || plain_grp WHEN 2 THEN 'top|' || kind || '|' || plain ELSE collection || '|' || path END;
-- A list may name a release whose folder is written differently.
CREATE TEMP TABLE known AS SELECT kind, plain, plain_grp, min(id) id FROM temp.lists WHERE id IS NOT NULL AND plain_grp IS NOT NULL GROUP BY 1, 2, 3 HAVING count(DISTINCT id) = 1;
CREATE INDEX temp.known_by ON known(kind, plain, plain_grp);
-- But not if the list was about another folder in the same collection.
CREATE TEMP TABLE taken AS SELECT DISTINCT collection, id FROM c WHERE id IS NOT NULL;
CREATE INDEX temp.taken_by ON taken(id, collection);
UPDATE c SET id = (SELECT k.id FROM known k WHERE k.kind = c.kind AND k.plain = c.plain AND k.plain_grp = c.plain_grp
    AND NOT EXISTS (SELECT 1 FROM taken t WHERE t.id = k.id AND t.collection = c.collection)) WHERE id IS NULL AND sure = 1;
CREATE INDEX temp.c_place ON c(collection, short);
UPDATE c SET key = COALESCE(CAST(id AS TEXT), old);
-- The best-of lists hold nothing that isn't in CSDb's own collections, so a copy there joins its original, if that is clear.
CREATE TEMP TABLE one AS SELECT kind, plain, min(key) key FROM c WHERE titled AND NOT top AND collection LIKE 'CSDB-%' GROUP BY 1, 2 HAVING count(DISTINCT key) = 1;
CREATE INDEX temp.one_by ON one(kind, plain);
UPDATE c SET key = COALESCE((SELECT o.key FROM one o WHERE o.kind = c.kind AND o.plain = c.plain), key) WHERE sure = 2 AND id IS NULL;
DELETE FROM releases;
INSERT INTO releases SELECT key, min(kind), min(name), max(grp), max(year), max(id), min(plain), max(plain_grp),
        CASE WHEN min(kind) = 1 THEN COALESCE(min(family), key) ELSE key END, json_group_array(json_array(collection, path))
    FROM (SELECT * FROM c ORDER BY key, top) GROUP BY key ORDER BY key;
DELETE FROM groups;
CREATE INDEX temp.c_key ON c(key);
CREATE TEMP TABLE at AS SELECT key, rowid release FROM releases;
CREATE UNIQUE INDEX temp.at_key ON at(key);
DELETE FROM credits;
-- CSDb can file one release under two groups.
INSERT OR IGNORE INTO credits SELECT c.plain_grp, a.release, c.grp FROM c JOIN at a ON a.key = c.key WHERE c.plain_grp IS NOT NULL;
INSERT INTO groups SELECT plain, min(name), count(*) FROM credits GROUP BY plain;
-- Stars and saves are kept by key, so when a folder's key changes, note where it went. Several changes can follow each other.
CREATE TEMP TABLE moves AS SELECT old, new FROM (
    SELECT k.key old, c.key new, row_number() OVER (PARTITION BY k.key ORDER BY c.top, c.collection, c.path) n
    FROM keys k JOIN c ON c.collection = k.collection AND c.short = k.short
    WHERE k.key LIKE '%|%' AND NOT EXISTS (SELECT 1 FROM at a WHERE a.key = k.key)) WHERE n = 1;
CREATE UNIQUE INDEX temp.moves_old ON moves(old);
UPDATE renamed SET new = (SELECT m.new FROM moves m WHERE m.old = renamed.new) WHERE new IN (SELECT old FROM moves);
INSERT OR REPLACE INTO renamed SELECT old, new FROM moves;
INSERT OR IGNORE INTO renamed SELECT old, min(key) FROM c GROUP BY old HAVING count(DISTINCT key) = 1 AND min(key) <> old;
DELETE FROM renamed WHERE old IN (SELECT key FROM at) OR new NOT IN (SELECT key FROM at);
INSERT OR REPLACE INTO keys SELECT collection, short, key FROM c ORDER BY path DESC;
INSERT INTO words(words) VALUES('delete-all');
INSERT INTO words(rowid, t) SELECT rowid, plain || char(10) || COALESCE(plain_grp, '') FROM releases;
DROP TABLE temp.c; DROP TABLE temp.clash; DROP TABLE temp.known; DROP TABLE temp.one; DROP TABLE temp.taken; DROP TABLE temp.at; DROP TABLE temp.moves;
";
