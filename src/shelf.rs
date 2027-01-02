//! The boxes of discs, and what has been starred.
use crate::{discs::{competitions, Disc}, model::Release, party::{competition, spot}, store::Store};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Which disc to open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Mixed(String),
    /// `version` is the update whose entries are new, if it was opened from one.
    Party { #[serde(default)] year: i32, name: String, #[serde(default)] version: Option<String> },
    Kept(String),
    /// A disk made from one year of the library.
    Old(i32),
    Favourites,
}

/// A starred disc, exactly as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept { pub what: What, pub title: String, pub disc: Disc, /** What is on an old disk. Mixed disks find theirs in their update. */ #[serde(default)] pub releases: Vec<Release> }

/// The last disk made from a year. It has its releases, so it opens without the drive or the index.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OldDisk { /** In milliseconds. */ pub made: u64, pub disc: Disc, pub releases: Vec<Release> }

#[derive(Clone, Debug, PartialEq)]
pub struct Disk { pub title: String, pub subtitle: String, pub what: What }
#[derive(Clone, Debug, PartialEq)]
pub struct DiskBox { pub name: String, pub disks: Vec<Disk> }

pub const NEW: &str = "What's new";
pub const DISCS: &str = "starred disc";
pub const RELEASES: &str = "starred release";
pub const OLD: &str = "old disk";

/// The latest update that has its disk, and the day it was first seen.
pub fn latest(s: &Store) -> Option<(String, String)> { s.versions().into_iter().find(|(v, _)| s.has("disc", v)) }
/// The competitions it brought entries for.
fn brought(s: &Store) -> Vec<(i32, String)> { latest(s).and_then(|(v, _)| s.get("competitions", &v)).unwrap_or_default() }
/// The same, in a form that can be compared.
pub fn fresh(s: &Store) -> Vec<String> { brought(s).iter().map(|(y, n)| competition(*y, n)).collect() }
/// Opens a competition with what is new in it marked, wherever it was opened from.
pub fn with_news(s: &Store, what: What) -> What {
    let What::Party { year, name, .. } = what else { return what };
    let version = latest(s).map(|l| l.0).filter(|_| fresh(s).contains(&competition(year, &name)));
    What::Party { year, name, version }
}

/// Favourites, then what the latest update brought.
pub fn boxes(s: &Store, search: &str) -> Vec<DiskBox> {
    let mut favourites: Vec<Disk> = s.all::<Kept>(DISCS).into_iter().map(|(key, k)| match k.what {
        What::Mixed(_) => Disk { title: k.title, subtitle: "Kept mixed disk".into(), what: What::Kept(key) },
        What::Old(_) => Disk { title: k.title, subtitle: "Kept old disk".into(), what: What::Kept(key) },
        what => Disk { title: k.title, subtitle: "Competition".into(), what: with_news(s, what) },
    }).collect();
    let stars = s.all::<Release>(RELEASES).len();
    if stars > 0 {
        let subtitle = format!("{stars} release{}", if stars == 1 { "" } else { "s" });
        favourites.insert(0, Disk { title: "My favourites".into(), subtitle, what: What::Favourites });
    }
    let mut out = vec![DiskBox { name: "Favourites".into(), disks: favourites }];
    if let Some((version, seen)) = latest(s) {
        let mut disks = vec![Disk { title: "Mixed disk".into(), subtitle: pretty(&seen), what: What::Mixed(version.clone()) }];
        disks.extend(brought(s).into_iter().map(|(year, name)| Disk { title: name.clone(), subtitle: "Competition".into(), what: What::Party { year, name, version: Some(version.clone()) } }));
        out.push(DiskBox { name: NEW.into(), disks });
    }
    let wanted = search.trim().to_lowercase();
    for b in &mut out { b.disks.retain(|d| d.title.to_lowercase().contains(&wanted)) }
    out.retain(|b| !b.disks.is_empty());
    out
}

/// A pick from the charts goes by its name here, because its key can change while the disk is open.
fn mixed_key(version: &str, d: &Disc) -> String {
    format!("{version}|{}", d.picks.iter().map(|p| d.extra.iter().find(|r| r.key == p.key).map_or(p.key.as_str(), |r| r.name.as_str())).collect::<Vec<_>>().join(","))
}

/// Competitions used to go by their name and the update they came in. Now it is their name and year.
pub fn bring_up_to_date(s: &Store) -> Result<()> {
    for (version, _) in s.versions() {
        if s.has("parties", &version) && !s.has("competitions", &version) { s.put("competitions", &version, &competitions(&s.releases(&version)))? }
    }
    let old: Vec<(String, Kept)> = s.all::<Kept>(DISCS).into_iter().filter(|(_, k)| matches!(k.what, What::Party { year: 0, .. })).collect();
    if old.is_empty() { return Ok(()) }
    let lists = s.lists();
    for (key, k) in old {
        let What::Party { name, .. } = &k.what else { continue };
        let listed = lists.iter().rev().filter(|e| e.collection.contains("party")).filter_map(|e| spot(&e.path)).find(|p| competition(0, p.party) == competition(0, name)).map(|p| p.year);
        let named = || name.as_bytes().windows(4).filter_map(|w| std::str::from_utf8(w).ok()?.parse::<i32>().ok()).find(|y| (1980..2100).contains(y));
        let Some(year) = listed.or_else(named) else { continue };
        let new = competition(year, name);
        if !s.has(DISCS, &new) { s.put(DISCS, &new, &Kept { what: What::Party { year, name: name.clone(), version: None }, ..k.clone() })? }
        s.remove(DISCS, &key)?;
    }
    Ok(())
}

/// Looks up picks from the charts again, because those folders are renumbered by every update. Gives those that have moved.
pub fn find_again(s: &Store, now: &dyn Fn(&str) -> Option<Release>) -> Result<Vec<Release>> {
    let mut moved = vec![];
    let mut look = |d: &mut Disc| {
        let before = moved.len();
        for r in &mut d.extra {
            let Some(n) = now(&r.key).filter(|n| n.entries != r.entries) else { continue };
            r.entries = n.entries;
            moved.push(r.clone())
        }
        moved.len() > before
    };
    for (key, d) in s.all::<Disc>("disc") { if !d.extra.is_empty() { s.change("disc", &key, &mut look)? } }
    for (key, k) in s.all::<Kept>(DISCS) { if !k.disc.extra.is_empty() { s.change(DISCS, &key, |k: &mut Kept| look(&mut k.disc))? } }
    Ok(moved)
}

/// Follows releases that are now known by another key, usually because CSDb's number for them has turned up.
/// Gives the old and new keys of those that had anything to move.
pub fn follow(s: &Store, new_key: &dyn Fn(&str) -> Option<String>) -> Result<Vec<(String, String)>> {
    let mut moved = vec![];
    for (old, mut r) in s.all::<Release>(RELEASES) {
        let Some(new) = new_key(&old) else { continue };
        r.id = new.parse().ok().or(r.id);
        for e in &mut r.entries { e.id = r.id }
        r.key = new.clone();
        if !s.has(RELEASES, &new) { s.put(RELEASES, &new, &r)? }
        s.remove(RELEASES, &old)?;
        moved.push((old, new));
    }
    // A disk that VICE has now must be saved where the next run will look. If there is a save there already, it started without it and must not replace it.
    for (copy, mut out) in s.all::<serde_json::Value>("disk in use") {
        let Some((key, file)) = out["key"].as_str().and_then(|k| k.split_once('\n')).map(|(k, f)| (k.to_string(), f.to_string())) else { continue };
        let Some(new) = new_key(&key) else { continue };
        let now = format!("{new}\n{file}");
        if s.has("saved disk", &now) { continue }
        out["key"] = now.into();
        s.put("disk in use", &copy, &out)?;
        moved.push((key, new));
    }
    // Old disks hold their own releases, and mixed disks those that are from the charts. The worker or the window may change them meanwhile.
    let olds: Vec<(&str, String, Disc, Vec<Release>)> = s.all::<OldDisk>(OLD).into_iter().map(|(k, d)| (OLD, k, d.disc, d.releases))
        .chain(s.all::<Kept>(DISCS).into_iter().map(|(k, d)| (DISCS, k, d.disc, d.releases)))
        .chain(s.all::<Disc>("disc").into_iter().map(|(k, d)| ("disc", k, d, vec![]))).filter(|d| !d.3.is_empty() || !d.2.extra.is_empty()).collect();
    for (space, key, disc, releases) in olds {
        // The other picks on a mixed disk are found in their update's list, which keeps the keys it had.
        let keys: Vec<&String> = if disc.extra.is_empty() { releases.iter().map(|r| &r.key).chain(&disc.seen).collect() } else { disc.extra.iter().map(|r| &r.key).collect() };
        let new: HashMap<String, String> = keys.into_iter().filter_map(|k| Some((k.clone(), new_key(k)?))).collect();
        if new.is_empty() { continue }
        let rename = |disc: &mut Disc, releases: &mut Vec<Release>| {
            for r in releases.iter_mut().chain(&mut disc.extra) {
                let Some(n) = new.get(&r.key) else { continue };
                r.key = n.clone();
                r.id = n.parse().ok().or(r.id);
                for e in &mut r.entries { e.id = r.id }
            }
            for p in &mut disc.picks { if let Some(n) = new.get(&p.key) { p.key = n.clone() } }
            disc.seen = disc.seen.drain().map(|k| new.get(&k).cloned().unwrap_or(k)).collect();
            true
        };
        match space {
            OLD => s.change(space, &key, |d: &mut OldDisk| rename(&mut d.disc, &mut d.releases))?,
            DISCS => s.change(space, &key, |k: &mut Kept| rename(&mut k.disc, &mut k.releases))?,
            _ => s.change(space, &key, |d: &mut Disc| rename(d, &mut vec![]))?,
        };
        moved.extend(releases.iter().chain(&disc.extra).filter_map(|r| Some((r.key.clone(), new.get(&r.key)?.clone()))));
    }
    // Everything else the person has decided about a release. Saves also name the file.
    for space in ["release setup", "disks", "saved disk", "game of"] {
        for (old, value) in s.all::<serde_json::Value>(space) {
            let (key, rest) = old.split_once('\n').map_or((old.as_str(), String::new()), |(k, f)| (k, format!("\n{f}")));
            let Some(now) = new_key(key) else { continue };
            let new = format!("{now}{rest}");
            if s.has(space, &new) { continue }
            s.put(space, &new, &value)?;
            s.remove(space, &old)?;
            moved.push((key.into(), now));
        }
    }
    moved.sort();
    moved.dedup();
    Ok(moved)
}

/// Adds or removes a star, and says whether there is one now.
fn toggle<T: Serialize>(s: &Store, space: &str, key: &str, value: &T) -> Result<bool> {
    if s.has(space, key) { s.remove(space, key)?; return Ok(false) }
    s.put(space, key, value)?;
    Ok(true)
}

pub fn star_mixed(s: &Store, version: &str) -> Result<bool> {
    let disc: Disc = s.get("disc", version).context("no disc yet")?;
    let seen = s.versions().into_iter().find(|v| v.0 == version).map(|v| v.1).unwrap_or_default();
    toggle(s, DISCS, &mixed_key(version, &disc), &Kept { what: What::Mixed(version.into()), title: pretty(&seen), disc, releases: vec![] })
}
pub fn star_party(s: &Store, year: i32, name: &str) -> Result<bool> {
    let what = What::Party { year, name: name.into(), version: None };
    toggle(s, DISCS, &competition(year, name), &Kept { what, title: name.into(), disc: Disc::default(), releases: vec![] })
}
/// The key doesn't come from the picks, because theirs can change.
fn old_key(year: i32, d: &OldDisk) -> String { format!("old {year} {}", d.made) }
pub fn star_old(s: &Store, year: i32) -> Result<bool> {
    let d: OldDisk = s.get(OLD, &year.to_string()).context("no disk yet")?;
    toggle(s, DISCS, &old_key(year, &d), &Kept { what: What::Old(year), title: year.to_string(), disc: d.disc, releases: d.releases })
}
/// The years that have a disk, last made first.
pub fn old_disks(s: &Store) -> Vec<(i32, OldDisk)> {
    let mut all: Vec<(i32, OldDisk)> = s.all::<OldDisk>(OLD).into_iter().filter_map(|(y, d)| Some((y.parse().ok()?, d))).collect();
    all.sort_by_key(|(_, d)| std::cmp::Reverse(d.made));
    all
}
pub fn star_release(s: &Store, r: &Release) -> Result<bool> { toggle(s, RELEASES, &r.key, r) }

/// Whether a disc has a star.
pub fn starred(s: &Store, what: &What) -> bool {
    match what {
        What::Mixed(v) => s.get::<Disc>("disc", v).is_some_and(|d| s.has(DISCS, &mixed_key(v, &d))),
        What::Party { year, name, .. } => s.has(DISCS, &competition(*year, name)),
        What::Kept(key) => s.has(DISCS, key),
        What::Old(year) => s.get::<OldDisk>(OLD, &year.to_string()).is_some_and(|d| s.has(DISCS, &old_key(*year, &d))),
        What::Favourites => false,
    }
}

/// "2026-12-26" as "26 Dec 2026". Shorter dates stay short.
pub fn pretty(date: &str) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let p: Vec<&str> = date.split('-').collect();
    let month = p.get(1).and_then(|m| m.parse::<usize>().ok()).and_then(|m| M.get(m.wrapping_sub(1)));
    match (month, p.get(2)) {
        (Some(m), Some(d)) => format!("{} {m} {}", d.trim_start_matches('0'), p[0]),
        (Some(m), None) => format!("{m} {}", p[0]),
        _ => date.into(),
    }
}
