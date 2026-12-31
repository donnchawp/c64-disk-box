//! Works out which of GameBase's games a release is. If in doubt, it doesn't say.
use crate::{dates, folders::short, gamebase::{inside, Game}, index::{family, Index, Item, Made}, library::{everything, subfolders, Library}, model::{Kind, Release}, old::{self, Known}};
use anyhow::{bail, Result};
use regex::Regex;
use rusqlite::{params, params_from_iter, OptionalExtension, Transaction, TransactionBehavior::Immediate};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, fs::{self, File}, path::{Path, PathBuf}, sync::LazyLock};

/// Assembly64's copy of GameBase's games.
pub const GAMEBASE: &str = "GAMEBase-games";
/// Words that may be filed after a title, as in "Armalyte, The".
const ARTICLES: [&str; 20] = ["the", "a", "an", "der", "die", "das", "ein", "eine", "le", "la", "les", "l'", "un", "une", "el", "los", "las", "il", "de", "het"];

/// Whether a game's name says it is a preview.
const PREVIEW: &str = "(instr(lower(name), 'preview') > 0)";

/// What a person said a release is. The name is kept because another collection may number games differently. 0 is none of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chosen { pub id: u32, pub name: String }
/// The game a release is, or those it may be. It is `sure` if the files said so and not only the title.
#[derive(Clone, Debug, PartialEq)]
pub enum Matched { One { id: u32, shot: String, sure: bool }, Several { ids: Vec<u32>, sure: bool } }

/// What GameBase's games and the library's are compared by.
pub fn title(name: &str) -> String {
    static LAST: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)^(.+?)[,_] ?({})( *[\[(+].*)?$", ARTICLES.join("|"))).unwrap());
    match LAST.captures(name.trim()) { Some(c) => dates::title(&format!("{} {}", &c[2], &c[1])), None => dates::title(name) }
}
/// The families that games with this title are in, however they file its article.
fn families(title: &str) -> Vec<String> {
    let moved = ARTICLES.iter().map(|a| a.trim_end_matches('\'')).filter_map(|a| Some(format!("{}{a}", title.strip_prefix(a).filter(|t| !t.is_empty())?)));
    [title.to_string(), format!("the{title}"), format!("{title}the")].into_iter().chain(moved).filter_map(|t| family(Kind::Game, &t)).collect()
}

/// Goes through GameBase's games in the library and finds which game each file is.
pub fn find(i: &Index, lib: &Library, dir: &Path, stop: &dyn Fn() -> bool) -> Result<()> {
    let check = || if stop() || !lib.connected() { bail!("interrupted") } else { Ok(()) };
    let mut stems: HashMap<String, Vec<(u32, String)>> = HashMap::new();
    {
        let mut q = i.0.prepare("SELECT stem, id, title FROM gb_games WHERE stem IS NOT NULL ORDER BY id")?;
        for (stem, id, t) in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))?.flatten() { stems.entry(stem).or_default().push((id, t)) }
    }
    let listed: HashSet<String> = i.0.prepare("SELECT path FROM copies WHERE collection = ?")?.query_map([GAMEBASE], |r| r.get(0))?.flatten().collect();
    let base = lib.folders.get(GAMEBASE).map(|f| lib.root.join(f));
    let mut found: Vec<(String, String, u32)> = vec![];
    // Files that could still be several games.
    let mut unsure: Vec<(String, PathBuf, Vec<u32>)> = vec![];
    for range in base.iter().flat_map(|b| subfolders(b)).flat_map(|letter| subfolders(&letter)) {
        check()?;
        for folder in subfolders(&range) {
            let (Some(base), Some(name)) = (&base, folder.file_name()) else { continue };
            let (whole, wanted) = (folder.strip_prefix(base)?.to_string_lossy().replace('\\', "/"), title(&name.to_string_lossy()));
            let path = Some(short(GAMEBASE, &whole)).filter(|s| listed.contains(s)).unwrap_or(whole);
            for file in everything(&folder).into_values() {
                let Some(all) = file.file_stem().and_then(|s| stems.get(&s.to_string_lossy().to_lowercase())) else { continue };
                let named: Vec<u32> = all.iter().filter(|g| g.1 == wanted).map(|g| g.0).collect();
                let ids = if all.len() == 1 || named.is_empty() { all.iter().map(|g| g.0).collect() } else { named };
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                found.extend(ids.iter().map(|id| (path.clone(), name.clone(), *id)));
                if ids.len() > 1 { unsure.push((path.clone(), file, ids)) }
            }
        }
    }
    check()?;
    let t = Transaction::new_unchecked(&i.0, Immediate)?;
    t.execute("DELETE FROM gb_files", [])?;
    for (path, file, id) in found { t.execute("INSERT OR IGNORE INTO gb_files VALUES(?, ?, ?)", params![path, file, id])?; }
    t.commit()?;

    let zips = dir.join("Games").is_dir();
    for (path, file, ids) in unsure {
        check()?;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Ok(size) = file.metadata().map(|m| m.len() as i64) else { continue };
        let (mut fit, mut all_read): (Vec<(u32, u32)>, _) = (vec![], true);
        for id in ids {
            all_read &= read_zip(i, dir, id)?;
            let crc = i.0.query_row("SELECT crc FROM gb_zips WHERE game = ? AND name = ? AND size = ?", params![id, name.to_lowercase(), size], |r| r.get(0)).optional()?;
            if let Some(crc) = crc { fit.push((id, crc)) }
        }
        // If the drive went, this isn't finished.
        if zips && !dir.join("Games").is_dir() { bail!("interrupted") }
        // A zip that can't be read could be the right one.
        if !all_read || fit.is_empty() { continue }
        // Disks are all one size, so that much says nothing.
        let Ok(all) = fs::read(&file) else { continue };
        let own = crc32fast::hash(&all);
        fit.retain(|f| f.1 == own);
        // Nothing, or the same file for two games, settles nothing.
        if let [(id, _)] = fit[..] { i.0.execute("DELETE FROM gb_files WHERE path = ? AND file = ? AND game <> ?", params![path, name, id])?; }
    }
    Ok(())
}

/// Notes what is in a game's zip, once. Says whether that is known.
fn read_zip(i: &Index, dir: &Path, id: u32) -> Result<bool> {
    if i.0.query_row("SELECT 1 FROM gb_zips WHERE game = ?", [id], |_| Ok(())).optional()?.is_some() { return Ok(true) }
    let zip: String = i.0.query_row("SELECT zip FROM gb_games WHERE id = ?", [id], |r| r.get(0))?;
    let Some(mut z) = inside(&zip).and_then(|p| zip::ZipArchive::new(std::io::BufReader::new(File::open(dir.join("Games").join(p)).ok()?)).ok()) else { return Ok(false) };
    let t = Transaction::new_unchecked(&i.0, Immediate)?;
    for n in 0..z.len() {
        let Ok(f) = z.by_index_raw(n) else { return Ok(false) };
        t.execute("INSERT INTO gb_zips VALUES(?, ?, ?, ?)", params![id, f.name().to_lowercase(), f.size() as i64, f.crc32()])?;
    }
    t.commit()?;
    Ok(!z.is_empty())
}

impl Index {
    /// A game that is already known by its number.
    pub fn this(&self, id: u32) -> Option<Matched> { Some(Matched::One { id, shot: self.game(id)?.shot, sure: true }) }
    /// The game a release is. With `titles_only` it stands for every version, so its own files say nothing.
    pub fn matched(&self, r: &Release, titles_only: bool, chosen: Option<&Chosen>) -> Option<Matched> {
        if r.kind != Kind::Game { return None }
        let ids = |sql: &str, with: &str| -> Vec<u32> { self.0.prepare_cached(sql).and_then(|mut q| Ok(q.query_map([with], |r| r.get(0))?.flatten().collect())).unwrap_or_default() };
        let one = |id: u32, sure: bool| Some(Matched::One { id, shot: self.0.query_row("SELECT shot FROM gb_games WHERE id = ?", [id], |r| r.get(0)).ok()?, sure });
        if !titles_only {
            for e in r.entries.iter().filter(|e| e.collection == GAMEBASE) {
                let all = ids("SELECT DISTINCT game FROM gb_files WHERE path = ?", &e.path);
                match all[..] { [] => {} [id] => return one(id, true), _ => return Some(Matched::Several { ids: all, sure: true }) }
            }
        }
        let all = ids("SELECT id FROM gb_games WHERE title = ? ORDER BY id", &title(&r.name));
        let known = chosen.filter(|c| c.id > 0 && self.game(c.id).is_some_and(|g| g.name == c.name));
        // A preview says so in its name, on CSDb as well as here.
        let alike = ids(&format!("SELECT id FROM gb_games WHERE title = ? AND {PREVIEW} = {} ORDER BY id", i32::from(r.name.to_lowercase().contains("preview"))), &title(&r.name));
        match (known, chosen, &(if alike.is_empty() || chosen.is_some() { all } else { alike })[..]) {
            (Some(c), ..) => one(c.id, false),
            (.., []) => None,
            (None, None, [id]) => one(*id, false),
            (.., ids) => Some(Matched::Several { ids: ids.to_vec(), sure: false }),
        }
    }

    /// Where a game is in Assembly64's copy of GameBase: folders and files, those that are certain first.
    pub fn game_files(&self, id: u32) -> Result<Vec<(String, String)>> {
        let all = self.0.prepare_cached("SELECT path, file FROM gb_files f WHERE game = ? ORDER BY (SELECT count(*) FROM gb_files o WHERE o.path = f.path AND o.file = f.file), path, file")?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.flatten().collect();
        Ok(all)
    }
    /// Whether the library has any version of a game.
    pub fn has_game(&self, id: u32) -> bool {
        if self.0.query_row("SELECT 1 FROM gb_files WHERE game = ?", [id], |_| Ok(())).is_ok() { return true }
        self.sole(id).is_some_and(|t| {
            let f = families(&t);
            // Several titles can share a family's name, so look at what each one says.
            let names = self.0.prepare_cached(&format!("SELECT DISTINCT name FROM releases WHERE family IN ({})", vec!["?"; f.len()].join(", "))).and_then(|mut q| Ok(q.query_map(params_from_iter(f), |r| r.get::<_, String>(0))?.flatten().any(|n| title(&n) == t)));
            names.unwrap_or(false)
        })
    }
    /// A game's title, if no other game has it. A preview of it doesn't count.
    pub(crate) fn sole(&self, id: u32) -> Option<String> {
        self.0.query_row(&format!("SELECT title FROM (SELECT id, title, count(*) OVER (PARTITION BY {PREVIEW}) n FROM gb_games WHERE title = (SELECT title FROM gb_games WHERE id = ?1)) WHERE id = ?1 AND n = 1"), [id], |r| r.get(0)).optional().ok()?
    }

    /// Every version of a game, or of all the games with its title if there are several: GameBase's own, then OneLoad64's, then the rest.
    pub fn versions_of(&self, id: u32) -> Result<Vec<Release>> {
        let t: String = self.0.query_row("SELECT title FROM gb_games WHERE id = ?", [id], |r| r.get(0))?;
        let f = families(&t);
        let marks = (1..=f.len()).map(|n| format!("?{n}")).collect::<Vec<_>>().join(", ");
        let titled = self.items(&format!("r.family IN ({marks})"), f.into_iter().map(Into::into).collect(), "0", None, usize::MAX, false)?.0.into_iter().map(|i| i.release);
        let own: Vec<Release> = self.game_files(id)?.iter().filter_map(|f| self.release_at(GAMEBASE, &f.0)).collect();
        // Its family's name could be another title's, and GameBase's folder could have only other games.
        let could_be = |r: &Release| match self.matched(r, false, None) { Some(Matched::One { id: i, .. }) => i == id, Some(Matched::Several { ids, .. }) => ids.contains(&id), None => false };
        let mut seen = HashSet::new();
        let mut all: Vec<Release> = own.into_iter().chain(titled.filter(could_be)).filter(|r| seen.insert(r.key.clone())).collect();
        let from = |r: &Release, c: &str| r.entries.iter().any(|e| e.collection == c);
        all.sort_by_key(|r| if from(r, GAMEBASE) { 0 } else if from(r, "OneLoad64") { 1 } else { 2 });
        Ok(all)
    }

    /// What can be run as this game, and the names of its files in GameBase's folder. With a title that others share, only GameBase's own copy is certain to be it.
    pub fn to_run(&self, id: u32) -> Result<(Vec<Release>, Vec<String>)> {
        let own = self.game_files(id)?;
        let versions = if self.sole(id).is_some() { self.versions_of(id)? } else { own.iter().take(1).filter_map(|f| self.release_at(GAMEBASE, &f.0)).collect() };
        Ok((versions, own.into_iter().map(|f| f.1).collect()))
    }
    /// The games in the library that GameBase says are from this year, or nothing if GameBase isn't used or isn't that new.
    pub(crate) fn dated(&self, year: i32) -> Result<Option<Vec<old::Game>>> {
        const YEAR: &str = "json_extract(about, '$.year')";
        let newest: Option<i32> = self.0.query_row(&format!("SELECT max({YEAR}) FROM gb_games"), [], |r| r.get(0))?;
        if newest.is_none_or(|n| n < year) { return Ok(None) }
        let mut q = self.0.prepare(&format!("SELECT id, title, about, (SELECT count(*) FROM gb_games o WHERE o.title = g.title) FROM gb_games g WHERE {YEAR} = ? ORDER BY id"))?;
        let all: Vec<(u32, String, String, usize)> = q.query_map([year], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? as usize)))?.flatten().collect();
        let mut out = vec![];
        for (id, title, about, namesakes) in all {
            let g: Game = serde_json::from_str(&about)?;
            if [&g.name, &g.publisher].iter().any(|n| n.to_lowercase().contains("preview")) { continue }
            // A folder with its name could have only another game in it.
            if self.to_run(id)?.0.is_empty() { continue }
            let mut count = 0;
            for f in families(&title) { count += self.0.prepare_cached("SELECT count(*) FROM releases WHERE family = ?")?.query_row([f], |r| r.get::<_, i64>(0))? as usize }
            // Nobody knows whose the cracks are, so games with one title share them.
            out.push(old::Game { title, maker: g.publisher, versions: vec![], known: Some(Known { id, count: count.div_ceil(namesakes.max(1)), educational: g.genre.starts_with("Educational") }) })
        }
        Ok(Some(out))
    }

    /// Games found by who made or published them, leaving out families in `had`.
    pub(crate) fn made(&self, found: Vec<(u32, String)>, had: &[Item]) -> Result<Vec<Made>> {
        let mut seen: HashSet<String> = had.iter().map(|i| i.family.clone()).collect();
        let mut out = vec![];
        for (id, why) in found {
            let sole = self.sole(id).is_some();
            let (versions, files) = self.to_run(id)?;
            let (n, Some(release)) = (versions.len(), versions.into_iter().next()) else { continue };
            let family = family(Kind::Game, &release.name).unwrap_or_default();
            // Two games can have one title, and even one folder.
            if if sole { seen.insert(family.clone()) } else { !had.iter().any(|i| i.family == family) } { out.push(Made { item: Item { release, versions: n, family }, why, game: id, files }) }
        }
        Ok(out)
    }
}
