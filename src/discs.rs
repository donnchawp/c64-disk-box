//! Chooses what goes on a disc, writes its note, and sorts the whole box.
use crate::{model::*, party::{competition, holds_parties, repair, spot, Spot}};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pick { pub key: String, pub reason: String, /** Of the same game, on an old disk. */ #[serde(default)] pub versions: usize, /** GameBase's number for it, and which of the release's files it is, if that is known. */ #[serde(default)] pub game: Option<u32>, #[serde(default)] pub files: Vec<String> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Disc {
    pub picks: Vec<Pick>,
    /// Everything already picked from this update, so another disc is different.
    pub seen: HashSet<String>,
    /// Picks that didn't come in the update.
    #[serde(default)]
    pub extra: Vec<Release>,
}

/// Where the picker checks a release before choosing it.
pub trait Source {
    /// `None` if CSDb can't say, for example when offline.
    fn details(&mut self, id: u32) -> Option<Details>;
    fn has_files(&mut self, r: &Release) -> bool;
}

/// Small random numbers; nothing here needs better ones.
pub struct Rng(pub u64);
impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) { for i in (1..v.len()).rev() { v.swap(i, self.below(i + 1)) } }
}

/// The same day a year earlier.
fn year_before(today: &str) -> String {
    let (y, rest) = today.split_at(4.min(today.len()));
    format!("{:04}{rest}", y.parse::<i32>().unwrap_or(0) - 1)
}
fn year_of(date: &str) -> i32 { date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0) }

/// One demo and two games. A slot is only left empty if nothing at all fits it.
pub fn make_disc(all: &[Release], liked: &HashSet<String>, seen: &HashSet<String>, source: &mut dyn Source, today: &str, rng: &mut Rng) -> Disc {
    let mut disc = Disc { seen: seen.clone(), ..Default::default() };
    let top = |r: &Release| r.rating_hint().is_some_and(|s| s >= 8);
    let fan = |r: &Release| liked.contains(&r.group);
    let any = |_: &Release| true;
    // Each slot tries its first wish, then settles for the next.
    type Wish<'a> = &'a dyn Fn(&Release) -> bool;
    let slots: [(Kind, Vec<Wish>); 3] = [
        (Kind::Demo, vec![&top, &any]),
        (Kind::Game, vec![&fan, &any]),
        (Kind::Game, vec![&any]),
    ];
    for (n, (kind, wishes)) in slots.into_iter().enumerate() {
        for wish in wishes {
            let mut pool: Vec<&Release> = all.iter().filter(|r| r.kind == kind && wish(r))
                .filter(|r| r.year >= year_of(today) - 1 || (r.id.is_none() && r.year == 0))
                .filter(|r| !disc.picks.iter().any(|p| p.key == r.key)).collect();
            rng.shuffle(&mut pool);
            // New faces first. The wildcard also leaves liked groups for their own slot.
            pool.sort_by_key(|r| (disc.seen.contains(&r.key), n == 2 && fan(r)));
            let Some((r, reason)) = pool.into_iter().find_map(|r| Some((r, suits(r, n == 1 && fan(r), source, today)?))) else { continue };
            disc.seen.insert(r.key.clone());
            disc.picks.push(Pick { key: r.key.clone(), reason, ..Default::default() });
            break;
        }
    }
    disc
}

/// Why this release suits the disc, or `None` if it is too old or has nothing to run.
fn suits(r: &Release, liked: bool, source: &mut dyn Source, today: &str) -> Option<String> {
    if !source.has_files(r) { return None }
    let Some(id) = r.id else { return Some("New to your library, date unknown".into()) };
    let known = source.details(id);
    if known.as_ref().and_then(|d| d.date.as_ref()).is_some_and(|d| *d < year_before(today)) { return None }
    Some(match (r.kind, known.map(|d| d.rating).filter(|s| *s > 0.0), r.rating_hint()) {
        (Kind::Demo, Some(s), _) => format!("Rated {s:.1} on CSDb"),
        // The list files unrated demos under 1.
        (Kind::Demo, None, Some(s)) if s > 1 => format!("Rated {s} on CSDb"),
        (Kind::Demo, ..) => "Not rated yet".into(),
        _ if liked => format!("Because you like {}", r.group),
        _ => "Wildcard".into(),
    })
}

/// A few facts about the update.
pub fn note_text(all: &[Release]) -> String {
    let count = |k| all.iter().filter(|r| r.kind == k).count();
    let mut parts = vec![];
    for (kind, one) in [(Kind::Game, "game"), (Kind::Demo, "demo"), (Kind::Music, "tune"), (Kind::Graphics, "picture")] {
        let n = count(kind);
        if n == 0 { continue }
        let mut part = format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        if kind == Kind::Game {
            let mut groups: HashMap<&str, usize> = HashMap::new();
            for r in all.iter().filter(|r| r.kind == kind && !r.group.is_empty()) { *groups.entry(&r.group).or_default() += 1 }
            if let Some((g, n)) = groups.into_iter().max_by_key(|(g, n)| (*n, std::cmp::Reverse(*g))).filter(|g| g.1 > 1) { part += &format!(", {n} of them from {g}") }
        }
        parts.push(part);
    }
    let total = format!("{} release{} on this one", all.len(), if all.len() == 1 { "" } else { "s" });
    let mut note = if parts.is_empty() { total + "." } else { format!("{total}: {}.", list(&parts)) };
    let parties: Vec<String> = competitions(all).into_iter().take(2).map(|p| p.1).collect();
    if !parties.is_empty() { note += &format!(" New entries from {}.", list(&parties)) }
    let newest = all.iter().map(|r| r.year).max().unwrap_or(0);
    let mags: Vec<String> = all.iter().filter(|r| r.kind == Kind::Discmag && r.year == newest).take(2).map(|r| r.name.clone()).collect();
    if !mags.is_empty() { note += &format!(" {} {} in too.", list(&mags), if mags.len() == 1 { "is" } else { "are" }) }
    note
}

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{}{} and {last}", most.join(", "), if items.iter().any(|i| i.contains(',')) { "," } else { "" }),
    }
}

/// A game's name without trainers, versions and notes: "Mappy V1.01 +6DH" is "mappy".
pub fn title_key(name: &str) -> String {
    static EXTRAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[[^\]]*\]|\([^)]*\)|\s[+&].*$|\sv\.?\d[\w.]*|\spreview(\s\d+)?\b|\s\d+%").unwrap());
    let key: String = EXTRAS.replace_all(name, " ").to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if key.is_empty() { name.to_lowercase() } else { key }
}

/// Puts cracks and versions of one game together, in the order first seen.
pub fn group_versions(all: Vec<Release>) -> Vec<Vec<Release>> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Vec<Release>> = vec![];
    for r in all {
        let key = if r.kind == Kind::Game { title_key(&r.name) } else { format!("\n{}", r.key) };
        match at.get(&key) {
            Some(&i) => out[i].push(r),
            None => { at.insert(key, out.len()); out.push(vec![r]) }
        }
    }
    out
}

/// Competitions with enough new entries for their own disc, biggest first.
/// Each is a year and a name.
pub fn competitions(all: &[Release]) -> Vec<(i32, String)> {
    let mut n: HashMap<String, (usize, i32, String)> = HashMap::new();
    for r in all {
        let mut own: Vec<Spot> = r.entries.iter().filter(|e| holds_parties(&e.collection)).filter_map(|e| spot(&e.path)).collect();
        own.dedup_by_key(|s| competition(s.year, s.party));
        for s in own { n.entry(competition(s.year, s.party)).or_insert_with(|| (0, s.year, repair(s.party))).0 += 1 }
    }
    let mut n: Vec<_> = n.into_values().filter(|(n, ..)| *n >= 5).collect();
    n.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    n.into_iter().map(|p| (p.1, p.2)).collect()
}

#[derive(Clone, Debug, Default)]
pub struct Filter { pub kind: Option<Kind>, pub recent: bool, pub hide_ai: bool, pub text: String }
impl Filter {
    pub fn matches(&self, r: &Release, known: Option<&Details>, today: &str) -> bool {
        if self.kind.is_some_and(|k| k != r.kind) || (self.hide_ai && known.is_some_and(|d| d.ai)) { return false }
        let since = year_before(today);
        let recent = match known.and_then(|d| d.date.as_ref()) {
            Some(d) => *d >= since,
            None => r.year >= year_of(&since) || r.year == 0,
        };
        let place = format!("{} {} {}", r.name, r.group, r.party().map(|p| p.name).unwrap_or_default()).to_lowercase();
        (recent || !self.recent) && self.text.to_lowercase().split_whitespace().all(|w| place.contains(w))
    }
}
