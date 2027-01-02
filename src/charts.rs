//! The best rated on CSDb, in the order that Assembly64's server has them, with the library's own files where it has them.
use crate::{assembly::{known_number, numbers, remember_number}, discs::Rng, fresh::Item, index::{plain, Index}, model::{Kind, Release}, store::Store};
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

/// How long an answer is good for, in seconds.
pub const DAY: u64 = 86_400;
const SPACE: &str = "chart";
/// Where it is kept what has been on a mixed disk.
const PICKED: &str = "chart picks";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chart { Demos, OneFile, Graphics, Music }
impl Chart {
    pub const ALL: [Chart; 4] = [Chart::Demos, Chart::OneFile, Chart::Graphics, Chart::Music];
    pub fn label(self) -> &'static str { match self { Chart::Demos => "Demos", Chart::OneFile => "One-file demos", Chart::Graphics => "Graphics", Chart::Music => "Music" } }
    /// What the server calls it.
    pub fn name(self) -> &'static str { match self { Chart::Demos => "demos", Chart::OneFile => "onefiledemos", Chart::Graphics => "graphics", Chart::Music => "music" } }
    /// Assembly64 also keeps it as a folder, which is as old as the last update.
    fn folder(self) -> &'static str { match self { Chart::Demos => "CSDB-demos-top200", Chart::OneFile => "CSDB-demos-onefile-top200", Chart::Graphics => "CSDB-graphics-top200", Chart::Music => "CSDB-music-top200" } }
    fn kind(self) -> Kind { match self { Chart::Demos | Chart::OneFile => Kind::Demo, Chart::Graphics => Kind::Graphics, Chart::Music => Kind::Music } }
}

/// One place in a chart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub place: u32,
    pub score: Option<f32>,
    /// CSDb's number. The folders don't have it.
    pub id: Option<u32>,
    pub category: u32,
    pub name: String,
    /// The library's own, if it is known which that is.
    pub release: Option<Release>,
}
impl Placed {
    /// What to run: the library's, or one to be fetched.
    pub fn to_run(&self) -> Option<Release> {
        if self.release.is_some() { return self.release.clone() }
        Some(Item { id: self.id?, category: self.category, name: self.name.clone(), group: String::new(), date: None, added: String::new(), ai: false }.release())
    }
}

/// A chart as it was last seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Listed { /** In seconds, or 0 if it is from the library's folder. */ pub asked: u64, pub places: Vec<Placed> }
impl Listed {
    /// Whether anybody has looked at this chart, even if there was nothing to see.
    pub fn wanted(s: &Store, c: Chart) -> bool { s.has(SPACE, c.name()) }
    pub fn load(s: &Store, c: Chart) -> Listed { s.get(SPACE, c.name()).unwrap_or_default() }
    pub fn save(&self, s: &Store, c: Chart) -> Result<()> { s.put(SPACE, c.name(), self) }

    /// What the library's folder says.
    pub fn of_folder(index: &Index, c: Chart) -> Result<Listed> {
        // Such as "006. Edge of Disgrace" or "001. (9.9) MUCSUFLISUPER".
        static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)\. (?:\((\d+\.\d+)\) )?").unwrap());
        let mut places: Vec<Placed> = index.all_in(c.folder(), c.kind())?.into_iter().filter_map(|r| {
            let path = r.entries.iter().find(|e| e.collection == c.folder())?.path.clone();
            let m = PLACE.captures(&path)?;
            Some(Placed { place: m[1].parse().ok()?, score: m.get(2).and_then(|s| s.as_str().parse().ok()), id: r.id, category: 0, name: r.name.clone(), release: Some(r) })
        }).collect();
        places.sort_by_key(|p| p.place);
        Ok(Listed { asked: 0, places })
    }

    /// Finds them in the library.
    pub fn find(&mut self, index: &Index, s: &Store, c: Chart) -> Result<()> {
        let keys: HashMap<u32, String> = numbers(s).into_iter().map(|(key, id)| (id, key)).collect();
        let mut named: HashMap<String, usize> = HashMap::new();
        for p in &self.places { *named.entry(plain(&p.name)).or_default() += 1 }
        for p in &mut self.places {
            let Some(id) = p.id else { continue };
            let sure = match index.by_key(&id.to_string()) { Some(r) => Some(r), None => keys.get(&id).and_then(|k| index.by_key(k)) };
            // Two places with one name can't be told apart by it.
            let found = match sure {
                Some(r) => Some(r),
                None if named[&plain(&p.name)] > 1 => None,
                None => by_name(index.by_name(&p.name, c.kind())?, c).filter(|r| r.id.or_else(|| known_number(s, &r.key)).is_none_or(|n| n == id)),
            };
            p.release = found;
            // A name alone may be wrong, and this is for good. Those are looked up by their group too once they are on screen.
            if let Some(r) = p.release.as_ref().filter(|r| r.id.is_none() && known_number(s, &r.key).is_none() && r.entries.iter().any(|e| e.collection == c.folder())) { remember_number(s, &r.key, id)? }
        }
        Ok(())
    }

    /// Leaves those whose folder is empty to be fetched. Says whether there were any.
    pub fn without_empty(&mut self, has: &mut dyn FnMut(&Release) -> bool) -> bool {
        // The folder's chart doesn't say what to fetch.
        if self.asked == 0 { return false }
        let mut any = false;
        for p in &mut self.places { if p.release.as_ref().is_some_and(|r| !has(r)) { p.release = None; any = true } }
        any
    }
}

/// The one in the chart's own folder, or else the only one that CSDb has. A wrong guess would run something else.
fn by_name(all: Vec<Release>, c: Chart) -> Option<Release> {
    let only = |from: &dyn Fn(&str) -> bool| {
        let mut these = all.iter().filter(|r| r.entries.iter().any(|e| from(&e.collection)));
        (these.next().cloned(), these.next().is_some())
    };
    match only(&|x| x == c.folder()) {
        (Some(r), false) => Some(r),
        (Some(_), true) => None,
        (None, _) => match only(&|x| x.starts_with("CSDB-")) { (r, false) => r, _ => None },
    }
}

/// A demo from the charts for a mixed disk, and why. All of them have their turn before any comes back.
pub fn pick(s: &Store, charts: &[(Chart, Listed)], taken: &[String], has: &mut dyn FnMut(&Release) -> bool, rng: &mut Rng) -> Option<(Release, String)> {
    let mut had: HashSet<String> = s.get(PICKED, "had").unwrap_or_default();
    // The number stays when a key changes.
    let name = |r: &Release| r.id.or_else(|| known_number(s, &r.key)).map_or_else(|| r.key.clone(), |n| n.to_string());
    let mut all: Vec<(&Release, Chart, u32)> = charts.iter().flat_map(|(c, l)| l.places.iter().filter_map(|p| Some((p.release.as_ref()?, *c, p.place)))).filter(|(r, ..)| !taken.contains(&r.key)).collect();
    rng.shuffle(&mut all);
    all.sort_by_cached_key(|(r, ..)| had.contains(&name(r)));
    let (r, c, place) = all.into_iter().find(|(r, ..)| has(r))?;
    // They have all been on one, so it starts again.
    if had.contains(&name(r)) { had.clear(); }
    had.insert(name(r));
    let _ = s.put(PICKED, "had", &had);
    Some((r.clone(), format!("No. {place} in CSDb's {} chart", if c == Chart::OneFile { "one-file demo" } else { "demo" })))
}
