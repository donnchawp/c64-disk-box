//! What an update contains.
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind { Demo, Game, Graphics, Music, Tool, Discmag, Intro, Other }

/// One line of an Assembly64 update list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub version: String,
    pub collection: String,
    pub path: String,
    pub id: Option<u32>,
    pub name: String,
    pub group: String,
    pub year: i32,
}

/// One release, however many lists it appeared in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub key: String,
    pub id: Option<u32>,
    pub name: String,
    pub group: String,
    pub year: i32,
    pub kind: Kind,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Party { pub name: String, pub compo: String, pub place: u32 }

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Details {
    pub date: Option<String>,
    pub rating: f32,
    pub ai: bool,
    pub image_url: Option<String>,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Demo, Kind::Game, Kind::Graphics, Kind::Music, Kind::Tool, Kind::Discmag, Kind::Intro, Kind::Other];

    pub fn of_collection(name: &str) -> Kind {
        let has = |s| name.contains(s);
        // Before the rest, because these are the tunes from demos and games.
        if has("HVSC") || has("sid") || has("music") { Kind::Music }
        else if has("demos") { Kind::Demo }
        else if has("games") || has("easyflash") || ["Assembly64-crt", "Blast-from-the-past", "C64Tapes-org", "OneLoad64"].contains(&name) { Kind::Game }
        else if has("graphics") { Kind::Graphics }
        else if has("tools") || has("utils") { Kind::Tool }
        else if has("discmags") { Kind::Discmag }
        else if has("intros") { Kind::Intro }
        else { Kind::Other }
    }

    /// What to call one of them, or nothing if it isn't known.
    pub fn one(self) -> &'static str {
        match self {
            Kind::Demo => "Demo", Kind::Game => "Game", Kind::Graphics => "Graphics", Kind::Music => "Music",
            Kind::Tool => "Tool", Kind::Discmag => "Discmag", Kind::Intro => "Intro", Kind::Other => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Demo => "Demos", Kind::Game => "Games", Kind::Graphics => "Graphics", Kind::Music => "Music",
            Kind::Tool => "Tools", Kind::Discmag => "Discmags", Kind::Intro => "Intros", Kind::Other => "Other",
        }
    }
}

impl Release {
    /// Assembly64 files some demos under their CSDb rating, rounded down.
    pub fn rating_hint(&self) -> Option<u8> {
        self.entries.iter().find(|e| e.collection.contains("rating")).and_then(|e| e.path.split('/').next()?.parse().ok())
    }

    /// The competition it was entered in. Place 0 means it wasn't placed.
    pub fn party(&self) -> Option<Party> {
        static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)\. ").unwrap());
        let e = self.entries.iter().find(|e| e.collection.contains("party"))?;
        let mut parts = e.path.split('/').skip(1);
        let (name, compo, entry) = (parts.next()?, parts.next()?, parts.next()?);
        let place = PLACE.captures(entry).and_then(|c| c[1].parse().ok()).unwrap_or(0);
        Some(Party { name: name.into(), compo: compo.into(), place })
    }
}

/// Puts the same release from different lists together.
pub fn merge(entries: Vec<Entry>) -> Vec<Release> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Release> = vec![];
    for e in entries {
        let key = e.id.map(|i| i.to_string()).unwrap_or_else(|| crate::index::name_key(Kind::of_collection(&e.collection), &e.name, &e.group));
        let kind = Kind::of_collection(&e.collection);
        match at.get(&key) {
            Some(&i) => { out[i].kind = out[i].kind.min(kind); out[i].entries.push(e) }
            None => {
                at.insert(key.clone(), out.len());
                out.push(Release { key, id: e.id, name: e.name.clone(), group: e.group.clone(), year: e.year, kind, entries: vec![e] });
            }
        }
    }
    out
}
