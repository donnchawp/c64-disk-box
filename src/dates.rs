//! Works out when games came out. The library doesn't say, but their music does.
use crate::{discs::title_key, index::Index, library::Library, model::Kind};
use anyhow::{bail, Result};
use rusqlite::{params, Transaction, TransactionBehavior::Immediate};
use std::{collections::HashMap, fs::File, io::Read, path::Path, sync::LazyLock, thread};

/// Tunes from games, and tunes by composer, which are games' as often as not.
const FROM_GAMES: &str = "HVSC-games";
const BY_COMPOSER: &str = "HVSC-musicians";
/// Read between looks at whether to stop.
const BATCH: usize = 256;
const READERS: usize = 8;
/// Newer games are hardly ever cracked more often than this. An older one is, but may only have a newer remix here.
const MOST_VERSIONS: usize = 15;
const RECENT: i32 = 2000;

#[derive(Clone, Debug, PartialEq)]
pub struct Tune { pub title: String, pub year: Option<i32>, pub maker: String }

/// Reads the start of a tune. Years such as "199?" and "1993-94" are left out.
pub fn read_tune(header: &[u8]) -> Option<Tune> {
    static WHEN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^((?:19[89]|20\d)\d)(?: (.*))?$").unwrap());
    if header.len() < 0x76 || !matches!(&header[..4], b"PSID" | b"RSID") { return None }
    let text = |at: usize| header[at..at + 32].iter().take_while(|b| **b != 0).map(|b| *b as char).collect::<String>();
    let released = text(0x56);
    let when = WHEN.captures(&released);
    Some(Tune {
        title: text(0x16),
        year: when.as_ref().and_then(|c| c[1].parse().ok()),
        maker: when.and_then(|c| Some(c.get(2)?.as_str().replace("<?>", "").trim().to_string())).unwrap_or_default(),
    })
}

/// What games and their tunes are matched by.
pub fn title(name: &str) -> String {
    let name = name.trim();
    title_key(name.get(..4).filter(|t| t.eq_ignore_ascii_case("the ")).map_or(name, |_| &name[4..]))
}

/// Gives each game the year of the earliest tune with its title, because later ones are remixes.
pub fn date_games(i: &Index, lib: &Library, stop: &dyn Fn() -> bool) -> Result<()> {
    // How each title is spelt, and how many versions it has.
    let mut games: HashMap<String, (HashMap<String, String>, usize)> = HashMap::new();
    {
        let mut q = i.0.prepare("SELECT name, family FROM releases WHERE kind = ?")?;
        let mut rows = q.query([Kind::Game as i64])?;
        while let Some(r) = rows.next()? {
            let name: String = r.get(0)?;
            let g = games.entry(title(&name)).or_default();
            g.0.entry(r.get(1)?).or_insert(name);
            g.1 += 1;
        }
    }
    games.retain(|t, _| t.chars().count() >= 3);

    let mut q = i.0.prepare("SELECT c.collection, c.path, c.name FROM copies c WHERE c.collection IN (?1, ?2) AND NOT EXISTS (SELECT 1 FROM tunes t WHERE t.collection = c.collection AND t.path = c.path)")?;
    let wanted: Vec<(String, String)> = q.query_map([FROM_GAMES, BY_COMPOSER], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.flatten()
        .filter(|(c, _, name)| c == FROM_GAMES || games.contains_key(&title(name))).map(|(c, p, _)| (c, p)).collect();
    drop(q);
    let check = || if stop() || !lib.connected() { bail!("interrupted") } else { Ok(()) };
    for batch in wanted.chunks(BATCH) {
        check()?;
        let read: Vec<(&(String, String), Tune)> = thread::scope(|s| {
            let all: Vec<_> = batch.chunks(BATCH / READERS).map(|part| s.spawn(move || part.iter().filter_map(|w| Some((w, read_file(&lib.root.join(lib.folders.get(&w.0)?).join(&w.1))?))).collect::<Vec<_>>())).collect();
            all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        // Titles for competitions may be written meanwhile, so wait for them.
        let t = Transaction::new_unchecked(&i.0, Immediate)?;
        for ((c, p), x) in read { t.execute("INSERT OR REPLACE INTO tunes VALUES(?, ?, ?, ?, ?)", params![c, p, x.title, x.year, x.maker])?; }
        t.commit()?;
    }
    check()?;

    let mut dates: HashMap<String, (i32, String)> = HashMap::new();
    {
        let mut q = i.0.prepare("SELECT title, year, maker FROM tunes WHERE year IS NOT NULL ORDER BY year, collection, path")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? { dates.entry(title(&r.get::<_, String>(0)?)).or_insert((r.get(1)?, r.get(2)?)); }
    }
    let t = Transaction::new_unchecked(&i.0, Immediate)?;
    t.execute("DELETE FROM dates", [])?;
    for (title, (spellings, versions)) in &games {
        let Some((year, maker)) = dates.get(title).filter(|d| d.0 < RECENT || *versions <= MOST_VERSIONS) else { continue };
        for name in spellings.values() { i.set_year(name, *year, maker)? }
    }
    t.execute("INSERT OR REPLACE INTO notes VALUES('dated', 'yes')", [])?;
    Ok(t.commit()?)
}

fn read_file(f: &Path) -> Option<Tune> {
    let mut b = [0; 0x76];
    File::open(f).ok()?.read_exact(&mut b).ok()?;
    read_tune(&b)
}
