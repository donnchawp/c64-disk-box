//! CSDb's numbers for releases, from Assembly64's own server.
use crate::{charts::{Chart, Placed}, fresh::{File as Listed, Item as New, PAGE}, csdb::{contact, now, Fetch, Kept, Manners, MONTH}, index::plain, model::{Kind, Release}, party::holds_parties, store::Store};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{collections::{HashMap, HashSet}, fs::{self, File}, path::PathBuf, sync::Arc, time::Duration};

const SERVER: &str = "https://hackerswithstyle.se/leet";
/// The most answers to ask for at once. If all are used, there may be more.
const MOST: usize = 50;
/// Where the numbers are kept. A release's own key never changes because of one.
const NUMBERS: &str = "number";

/// Something the server has. If several groups made it, it only says which was first.
struct Item { id: u32, name: String, group: String, year: i32, kind: Kind }

/// What the server's categories hold, if they are from CSDb.
pub(crate) fn kind_of(category: u32) -> Option<Kind> {
    Some(match category { 0 | 10 => Kind::Game, 1 => Kind::Demo, 3 => Kind::Graphics, 4 => Kind::Music, 5 => Kind::Discmag, 8 => Kind::Tool, 2 | 6 | 7 | 9 => Kind::Other, _ => return None })
}

fn read(reply: &[u8]) -> Result<Answer> {
    #[derive(Deserialize)]
    struct Raw { id: String, name: Option<String>, group: Option<String>, year: Option<i32>, category: u32 }
    let all = serde_json::from_slice::<Vec<Raw>>(reply)?;
    let whole = all.len() < MOST;
    let items = all.into_iter().filter_map(|r| {
        // Only these are from CSDb, where the number is CSDb's own.
        let kind = kind_of(r.category)?;
        Some(Item { id: r.id.parse().ok()?, name: plain(&r.name?), group: plain(&r.group.unwrap_or_default()), year: r.year.unwrap_or(0), kind })
    }).collect();
    Ok(Answer { items, whole })
}

/// The longest part of a name made of plain letters, digits and a few signs. Nothing else may be sent, as
/// the server can't search for it. It looks for names that contain this, and the whole name is compared here.
fn sendable(name: &str) -> &str {
    name.split(|c: char| !(c.is_ascii_alphanumeric() || " +.#".contains(c))).map(str::trim).max_by_key(|p| p.len()).unwrap_or("")
}

struct Answer { items: Vec<Item>, whole: bool }

pub struct Assembly {
    manners: Manners,
    /// What was asked lately, as a page of versions all have the same name.
    lately: HashMap<String, Arc<Answer>>,
    /// Only the copy of the app that holds this file asks anything.
    pub lock: Option<PathBuf>,
    held: Option<File>,
}
impl Assembly {
    /// Its author has been promised one request at a time, with a pause after each.
    pub fn new(gap: Duration) -> Assembly { Assembly { manners: Manners::new("assembly", gap, Some(3)), lately: HashMap::new(), lock: None, held: None } }

    /// CSDb's number for a release, if exactly one there can be it.
    pub fn number(&mut self, store: &Store, fetch: &impl Fetch, r: &Release) -> Option<u32> {
        if let Some(k) = store.get::<Kept<Option<u32>>>(NUMBERS, &r.key) {
            if k.value.is_some() || now().saturating_sub(k.asked) < MONTH { return k.value }
        }
        // Without an address, CSDb can't be asked for the picture either.
        contact(store)?;
        let entry = r.entries.last()?;
        let untitled = holds_parties(&entry.collection) && plain(&r.name) == plain(&r.group);
        if untitled || r.kind == Kind::Intro || !r.entries.iter().any(|e| e.collection.starts_with("CSDB")) { return None }
        // Trouble says nothing about the release, so it isn't kept.
        let value = self.find(store, fetch, r).ok()?;
        let _ = store.put(NUMBERS, &r.key, &Kept { asked: now(), value });
        value
    }

    fn find(&mut self, store: &Store, fetch: &impl Fetch, r: &Release) -> Result<Option<u32>> {
        let (name, group) = (sendable(&r.name), sendable(&r.group));
        if name.len() < 2 { return Ok(None) }
        let (called, by) = (plain(&r.name), plain(&r.group));
        let year = |i: &&Item| r.year == 0 || i.year == 0 || i.year == r.year;
        let all = self.ask(store, fetch, &format!("repo:csdb name:\"{name}\""))?;
        let alike = |a: &Answer| -> HashSet<u32> { a.items.iter().filter(|i| i.name == called && i.kind == r.kind).filter(year).map(|i| i.id).collect() };
        let only = |ids: HashSet<u32>| if ids.len() == 1 { ids.into_iter().next() } else { None };
        if by.is_empty() { return Ok(if all.whole { only(alike(&all)) } else { None }) }
        let theirs: HashSet<u32> = all.items.iter().filter(|i| i.name == called && i.kind == r.kind && i.group == by).filter(year).map(|i| i.id).collect();
        if all.whole && !theirs.is_empty() && theirs == alike(&all) { return Ok(only(theirs)) }
        // Another group's may be theirs too, as only the first is given.
        if group.len() < 3 { return Ok(None) }
        let theirs = self.ask(store, fetch, &format!("repo:csdb name:\"{name}\" group:\"{group}\""))?;
        Ok(if theirs.whole { only(alike(&theirs)) } else { None })
    }

    fn ask(&mut self, store: &Store, fetch: &impl Fetch, query: &str) -> Result<Arc<Answer>> {
        if let Some(a) = self.lately.get(query) { return Ok(a.clone()) }
        let safe: String = query.bytes().map(|b| if b.is_ascii_alphanumeric() || b":.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let answer = self.get(store, fetch, &format!("search/aql/0/{MOST}?query={safe}"), read)?;
        if self.lately.len() >= 200 { self.lately.clear() }
        let a = Arc::new(answer);
        self.lately.insert(query.into(), a.clone());
        Ok(a)
    }

    /// Asks for one thing.
    fn get<T>(&mut self, store: &Store, fetch: &impl Fetch, what: &str, read: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
        if !self.ours() { anyhow::bail!("another copy of the app is asking") }
        let mut answer = None;
        self.manners.ask(store, || {
            let reply = fetch.assembly(&format!("{SERVER}/{what}"))?;
            // A page saying that it is busy is trouble too.
            answer = Some(read(&reply)?);
            Ok(vec![])
        })?;
        answer.context("no answer")
    }

    /// What was added in the last month, newest first, after the first `from`. Also says how many there were with those that are of no use.
    pub fn latest(&mut self, store: &Store, fetch: &impl Fetch, from: usize) -> Result<(Vec<New>, usize)> {
        #[derive(Deserialize)]
        struct Raw { id: String, name: Option<String>, group: Option<String>, released: Option<String>, updated: Option<String>, category: u32, #[serde(rename = "aiContent", default)] ai: bool }
        self.get(store, fetch, &format!("search/aql/{from}/{PAGE}?query=repo:csdb%20latest:1month"), |reply| {
            let all: Vec<Raw> = serde_json::from_slice(reply)?;
            let count = all.len();
            Ok((all.into_iter().filter_map(|r| {
                kind_of(r.category)?;
                Some(New { id: r.id.parse().ok()?, category: r.category, name: r.name?, group: r.group.unwrap_or_default(), date: r.released, added: r.updated?, ai: r.ai })
            }).collect(), count))
        })
    }
    /// A chart, in order. One that can't be used leaves a gap.
    pub fn chart(&mut self, store: &Store, fetch: &impl Fetch, chart: Chart) -> Result<Vec<Placed>> {
        #[derive(Deserialize)]
        struct Raw { id: String, name: Option<String>, category: u32, #[serde(rename = "siteRating")] score: Option<f32> }
        // Read afterwards, because a chart that is no use doesn't mean the server is in trouble.
        let reply = self.get(store, fetch, &format!("charts/{}", chart.name()), |reply| Ok(reply.to_vec()))?;
        let all: Vec<Raw> = serde_json::from_slice(&reply).context("the chart it sent can't be read")?;
        let places: Vec<Placed> = all.into_iter().zip(1..).filter_map(|(r, place)| {
            kind_of(r.category)?;
            Some(Placed { place, score: r.score, id: Some(r.id.parse().ok()?), category: r.category, name: r.name?, release: None })
        }).collect();
        if places.is_empty() { anyhow::bail!("the chart it sent is empty") }
        Ok(places)
    }
    /// The files of a release.
    pub fn files(&mut self, store: &Store, fetch: &impl Fetch, category: u32, id: u32) -> Result<Vec<Listed>> {
        #[derive(Deserialize)]
        struct Raw { #[serde(rename = "contentEntry")] all: Vec<Listed> }
        self.get(store, fetch, &format!("search/entries/{id}/{category}"), |reply| Ok(serde_json::from_slice::<Raw>(reply)?.all))
    }
    pub fn file(&mut self, store: &Store, fetch: &impl Fetch, category: u32, id: u32, file: u32) -> Result<Vec<u8>> {
        self.get(store, fetch, &format!("search/bin/{id}/{category}/{file}"), |reply| Ok(reply.to_vec()))
    }

    fn ours(&mut self) -> bool {
        let Some(file) = &self.lock else { return true };
        if self.held.is_none() {
            if let Some(d) = file.parent() { let _ = fs::create_dir_all(d); }
            self.held = File::options().create(true).append(true).open(file).ok().filter(|f| f.try_lock().is_ok());
        }
        self.held.is_some()
    }
    #[cfg(test)]
    pub fn rested(&mut self) { self.manners.rested() }
}

/// Every number found so far.
pub fn numbers(store: &Store) -> HashMap<String, u32> { store.all::<Kept<Option<u32>>>(NUMBERS).into_iter().filter_map(|(key, k)| Some((key, k.value?))).collect() }
/// Keeps a number that was found some other way.
pub fn remember_number(store: &Store, key: &str, id: u32) -> Result<()> { store.put(NUMBERS, key, &Kept { asked: now(), value: Some(id) }) }
pub fn known_number(store: &Store, key: &str) -> Option<u32> { store.get::<Kept<Option<u32>>>(NUMBERS, key)?.value }
