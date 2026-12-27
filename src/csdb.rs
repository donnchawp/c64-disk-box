//! Dates, ratings, pictures and competition results from CSDb, asked for slowly and remembered.
use crate::{capture::day, model::Details, store::Store};
use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use std::{io::Read, sync::LazyLock, thread, time::{Duration, Instant, SystemTime}};

/// `contact` is the e-mail address CSDb asks every program to send.
pub trait Fetch { fn get(&self, url: &str, contact: &str) -> Result<Vec<u8>>; }

/// CSDb has said to stop asking for a while.
#[derive(Debug)]
pub struct Blocked;
impl std::fmt::Display for Blocked { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("CSDb asked us to stop for a while") } }
impl std::error::Error for Blocked {}

/// CSDb's rules: https://csdb.dk/webservice/
pub fn user_agent(contact: &str) -> String { format!("C64DiskBox/{} (desktop app; {contact})", env!("CARGO_PKG_VERSION")) }

/// The user's e-mail address, sent only to CSDb. Without one, nothing is looked up.
pub fn contact(store: &Store) -> Option<String> { store.get("settings", "email") }
pub fn set_contact(store: &Store, email: &str) -> Result<()> {
    let e = email.trim();
    let whole = e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'));
    if !whole || !e.chars().all(|c| c.is_ascii_graphic() && !"();<>,\"".contains(c)) { bail!("That doesn't look like an e-mail address") }
    store.put("settings", "email", &e)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventEntry { pub id: u32, pub name: String, pub compo: String, pub place: u32, pub image_url: Option<String> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event { pub id: u32, pub name: String, pub date: Option<String>, pub entries: Vec<EventEntry> }

fn child<'a>(n: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> { n.children().find(|c| c.has_tag_name(tag)) }
fn text(n: Node, tag: &str) -> Option<String> {
    n.children().find(|c| c.has_tag_name(tag))?.text().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}
fn number(n: Node, tag: &str) -> u32 { text(n, tag).and_then(|t| t.parse().ok()).unwrap_or(0) }
fn date(n: Node, prefix: &str) -> Option<String> {
    let part = |p: &str| number(n, &format!("{prefix}{p}"));
    match (part("Year"), part("Month"), part("Day")) {
        (0, _, _) => None,
        (y, 0, _) => Some(format!("{y:04}")),
        (y, m, 0) => Some(format!("{y:04}-{m:02}")),
        (y, m, d) => Some(format!("{y:04}-{m:02}-{d:02}")),
    }
}

/// The release's details, and the event it was released at.
pub fn parse_release(xml: &str) -> Result<(Details, Option<u32>)> {
    let doc = Document::parse(xml)?;
    let r = child(doc.root_element(), "Release").context("CSDb has no such release")?;
    let event = child(r, "ReleasedAt").and_then(|a| child(a, "Event")).map(|e| number(e, "ID"));
    Ok((Details {
        date: date(r, "Release"),
        rating: text(r, "Rating").and_then(|t| t.parse().ok()).unwrap_or(0.0),
        ai: text(r, "AIUsage").is_some_and(|t| t.contains("Contains AI")),
        image_url: text(r, "ScreenShot"),
    }, event))
}

pub fn parse_event(xml: &str) -> Result<Event> {
    let doc = Document::parse(xml)?;
    let e = child(doc.root_element(), "Event").context("CSDb has no such event")?;
    let mut entries = vec![];
    for c in e.children().filter(|c| c.has_tag_name("Compo")) {
        let compo = text(c, "Type").unwrap_or_default();
        let mut in_compo: Vec<EventEntry> = child(c, "Releases").into_iter().flat_map(|r| r.children()).filter(|r| r.has_tag_name("Release"))
            .map(|r| EventEntry {
                id: number(r, "ID"), name: text(r, "Name").unwrap_or_default(), compo: compo.clone(),
                place: child(r, "Achievement").map(|a| number(a, "Place")).unwrap_or(0), image_url: text(r, "ScreenShot"),
            }).collect();
        in_compo.sort_by_key(|x| if x.place == 0 { u32::MAX } else { x.place });
        entries.extend(in_compo);
    }
    Ok(Event { id: number(e, "ID"), name: text(e, "Name").unwrap_or_default(), date: date(e, "Start"), entries })
}

/// The file name of a CSDb screenshot, or nothing if the address points anywhere else.
pub fn screenshot_name(url: &str) -> Option<String> {
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^https://csdb\.dk/gfx/releases/\d+/(\d+\.(?:png|gif|jpe?g))$").unwrap());
    Some(URL.captures(url)?[1].to_string())
}

/// The real thing.
pub struct Web(ureq::Agent);
impl Default for Web {
    fn default() -> Self {
        let c = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30)))
            // Following a redirect would send the user's address to another site.
            .max_redirects(0).build();
        Web(c.into())
    }
}
impl Fetch for Web {
    fn get(&self, url: &str, contact: &str) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut reply = match self.0.get(url).header("User-Agent", user_agent(contact)).call() {
            Err(ureq::Error::StatusCode(403 | 429)) => return Err(Blocked.into()),
            r => r?,
        };
        if !reply.status().is_success() { bail!("CSDb answered {}", reply.status()) }
        reply.body_mut().as_reader().take(8_000_000).read_to_end(&mut out)?;
        Ok(out)
    }
}

#[derive(Serialize, Deserialize)]
struct Kept<T> { asked: u64, value: T }

pub struct Csdb<F: Fetch> { pub fetch: F, pub gap: Duration, last: Option<Instant>, failed: Option<Instant> }

/// How long to leave CSDb alone after it fails to answer.
const REST: Duration = Duration::from_secs(60);
/// How long a new release's votes are kept.
const MONTH: u64 = 30 * 86400;
fn now() -> u64 { SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

impl<F: Fetch> Csdb<F> {
    pub fn new(fetch: F, gap: Duration) -> Self { Csdb { fetch, gap, last: None, failed: None } }

    fn ask(&mut self, store: &Store, url: &str) -> Result<Vec<u8>> {
        let contact = contact(store).ok_or_else(|| anyhow!("CSDb needs an e-mail address"))?;
        let (until, times): (u64, u32) = store.get("csdb", "blocked").unwrap_or_default();
        if now() < until { return Err(Blocked.into()) }
        if self.failed.is_some_and(|t| t.elapsed() < REST) { bail!("CSDb isn't answering") }
        if let Some(t) = self.last { thread::sleep(self.gap.saturating_sub(t.elapsed())) }
        // Counted from the end of the last request, so slow replies don't bunch up.
        let reply = self.fetch.get(url, &contact);
        self.last = Some(Instant::now());
        self.failed = reply.is_err().then(Instant::now);
        match &reply {
            Err(e) if e.is::<Blocked>() => store.put("csdb", "blocked", &(now() + wait_when_blocked(times + 1).as_secs(), times + 1))?,
            Ok(_) if times > 0 => store.remove("csdb", "blocked")?,
            _ => {}
        }
        reply
    }

    /// Votes on new releases still change, so those are asked for again after a month, if viewed.
    fn kept<T: Serialize + serde::de::DeserializeOwned>(&mut self, store: &Store, space: &str, id: u32, date: impl Fn(&T) -> Option<String>, parse: impl Fn(&str) -> Result<T>) -> Result<T> {
        let key = id.to_string();
        let old: Option<Kept<T>> = store.get(space, &key);
        let recent = day(SystemTime::now() - Duration::from_secs(90 * 86400));
        if let Some(k) = old.as_ref() {
            if now().saturating_sub(k.asked) < MONTH || date(&k.value).is_some_and(|d| d < recent) { return Ok(old.unwrap().value) }
        }
        let fresh = self.ask(store, &format!("https://csdb.dk/webservice/?type={space}&id={id}&depth={}", if space == "event" { 2 } else { 1 }))
            .and_then(|b| parse(&String::from_utf8_lossy(&b)));
        match (fresh, old) {
            (Ok(value), _) => { let k = Kept { asked: now(), value }; store.put(space, &key, &k)?; Ok(k.value) }
            (Err(_), Some(k)) => Ok(k.value),
            (Err(e), None) => Err(e),
        }
    }

    pub fn release(&mut self, store: &Store, id: u32) -> Result<(Details, Option<u32>)> {
        self.kept(store, "release", id, |r: &(Details, Option<u32>)| r.0.date.clone(), parse_release)
    }
    pub fn event(&mut self, store: &Store, id: u32) -> Result<Event> {
        self.kept(store, "event", id, |e: &Event| e.date.clone(), parse_event)
    }
    pub fn screenshot(&mut self, store: &Store, url: &str) -> Result<Vec<u8>> {
        if screenshot_name(url).is_none() { bail!("not a CSDb picture: {url}") }
        let b = self.ask(store, url)?;
        if image::load_from_memory(&b).is_err() { bail!("not a picture: {url}") }
        Ok(b)
    }
}

/// CSDb blocks for longer if a program keeps asking, so wait longer each time: a quarter of an hour, up to a day.
pub fn wait_when_blocked(times: u32) -> Duration { Duration::from_secs((900 << times.saturating_sub(1).min(7)).min(86400)) }

/// Details already looked up, without asking CSDb.
pub fn remembered(store: &Store, id: u32) -> Option<Details> {
    store.get::<Kept<(Details, Option<u32>)>>("release", &id.to_string()).map(|k| k.value.0)
}

/// A page on CSDb that says which competition it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Linked { Event(u32), Release(u32) }
/// Understands an address on CSDb, or just an event's number.
pub fn linked(text: &str) -> Option<Linked> {
    static PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:https?://)?(?:www\.)?csdb\.dk/(event|release)/[^?#]*\?(?:[^#]*&)?id=(\d+)").unwrap());
    let text = text.trim();
    let number = |t: &str| t.parse::<u32>().ok().filter(|n| *n > 0);
    if let Some(n) = number(text) { return Some(Linked::Event(n)) }
    let c = PAGE.captures(text)?;
    let n = number(&c[2])?;
    Some(if &c[1] == "event" { Linked::Event(n) } else { Linked::Release(n) })
}

/// The results already fetched for an event.
pub fn known_event(store: &Store, id: u32) -> Option<Event> { store.get::<Kept<Event>>("event", &id.to_string()).map(|k| k.value) }

/// The page a person would read.
pub fn page(kind: &str, id: u32) -> String { format!("https://csdb.dk/{kind}/?id={id}") }

/// CSDb's own search, for a person to look through.
pub fn search_page(text: &str) -> String {
    let safe: String = text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("https://csdb.dk/search/?seinsel=all&search={safe}")
}

pub fn all_remembered(store: &Store) -> std::collections::HashMap<u32, Details> {
    store.all::<Kept<(Details, Option<u32>)>>("release").into_iter().filter_map(|(id, k)| Some((id.parse().ok()?, k.value.0))).collect()
}
