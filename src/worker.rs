//! Everything slow: watching for updates, making discs and asking CSDb.
use crate::{assembly::{known_number, Assembly}, capture::{day, read_zip, Captured}, charts::{self, Chart, Listed}, csdb::{now, remembered, screenshot_name, Absent, Csdb, Event, Fetch, Linked}, fresh::{self, is_fresh, Fetching, List}, discs::{competitions, make_disc, Disc, Pick, Rng, Source}, index::Index, library::{new_titles, Library, Snapshot, GAMES}, model::{merge, Details, Entry, Kind, Release}, old::choose, party::{competition, entrants, holds_parties, same_name, spot, Entrant}, place::{self, Place}, shelf::{self, OldDisk, OLD}, store::{version_number, Store}};
use anyhow::{bail, Context, Result};
use std::{collections::{HashMap, HashSet, VecDeque}, fs, path::{Path, PathBuf}, sync::mpsc::{Receiver, RecvTimeoutError}, time::{Duration, Instant, SystemTime}};

/// An update is finished once nothing new has arrived for this long.
const QUIET: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updating(bool),
    /// The first look for updates is over.
    Checked,
    /// A disc was made or changed.
    Disc(String),
    /// A disk from this year was made, or why not.
    Old { year: i32, result: Result<(), String> },
    /// The boxes have changed.
    Shelf,
    /// Something new is known about this release.
    Looked(String),
    Party { year: i32, name: String, compos: Vec<(String, Vec<Entrant>)> },
    /// Whether a link that was pasted for a competition could be used.
    Linked { year: i32, name: String, result: Result<(), String> },
    /// The list of what was just released has been checked, or why it couldn't be.
    Fresh(Result<(), String>),
    /// The same for a chart.
    Chart { chart: Chart, /** Nothing if it was only looked for in the library. */ result: Option<Result<(), String>> },
    /// Releases on disks that have moved in the library.
    Found(Vec<Release>),
    /// One of a release's files is on its way.
    Fetching { key: String, at: usize, of: usize },
    /// A release's files are here, or why not.
    Fetched { key: String, result: Result<(), String> },
    Moved { from: Place, to: Result<Place, String> },
    /// Installed collections whose folders have gone. Empty when all is well again.
    Missing(Vec<String>),
}

/// Stops warning about these, until their folders come back and go again.
pub fn hide_missing(s: &Store, names: &[String]) -> Result<()> {
    let mut all = s.get::<Vec<String>>("settings", "hidden missing").unwrap_or_default();
    all.extend(names.iter().filter(|n| !all.contains(n)).cloned().collect::<Vec<_>>());
    s.put("settings", "hidden missing", &all)
}

pub enum Ask {
    Another(String),
    /// A disk of things from one year.
    Old { year: i32, index: PathBuf },
    /// Releases that have just come on screen; these go first.
    Show(Vec<Release>),
    Party { year: i32, name: String, version: Option<String> },
    /// Which competition on CSDb this is, as the person says.
    Link { year: i32, name: String, version: Option<String>, link: Linked },
    Library(Library),
    /// Checks what was just released, or reads on.
    Fresh { more: bool },
    /// Asks for a chart.
    Chart(Chart),
    /// Looks for what is in the charts in the library again.
    FindCharts,
    /// Gets the files of something that was just released, ahead of anything else.
    Fetch(Release),
    /// Nobody is waiting for those files any more.
    Forget,
    /// Copies everything to another folder and carries on there.
    Move { home: PathBuf, from: Place, to: Place },
}

/// A competition, with what the update lists say about it.
pub struct Party { year: i32, name: String, version: Option<String>, listed: Vec<Release> }
impl Party {
    pub fn new(s: &Store, year: i32, name: &str, version: Option<String>) -> Party {
        let this = competition(year, name);
        let listed: Vec<Entry> = s.lists().into_iter().filter(|e| holds_parties(&e.collection) && spot(&e.path).is_some_and(|s| competition(s.year, s.party) == this)).collect();
        Party { year, name: name.into(), version, listed: merge(listed) }
    }
    /// Its entries in the library, better named if CSDb's results are known.
    pub fn entries(&self, library: Option<&Library>, event: Option<&Event>) -> News {
        News::Party { year: self.year, name: self.name.clone(), compos: library.map(|l| entrants(self.year, &self.name, event, &self.listed, self.version.as_deref(), l)).unwrap_or_default() }
    }
}

/// What is left to ask CSDb about the competition that is open.
struct LookUp {
    party: Party,
    /// CSDb's number for it, if known.
    number: Option<u32>,
    /// The number was kept by name alone, as older versions did.
    by_name: bool,
    /// The person said which it is, and wants to know if that worked.
    pasted: bool,
    /// It was worked out from one entry's title, so it may be another party.
    guessed: bool,
    /// Releases that were in it, the best to ask about last.
    releases: Vec<u32>,
}

pub struct Keeper<F: Fetch> {
    pub store: Store,
    pub library: Option<Library>,
    pub csdb: Csdb<F>,
    pub assembly: Assembly,
    pub updates: PathBuf,
    pub pictures: PathBuf,
    /// Files of what was just released.
    downloads: PathBuf,
    /// Where everything in the library is listed.
    index: PathBuf,
    read: HashMap<PathBuf, (SystemTime, u64)>,
    updating: bool,
    /// Collections last reported as missing.
    missing: Vec<String>,
    /// The library should be checked for lists that were missed.
    recheck: bool,
}

impl<F: Fetch> Keeper<F> {
    pub fn new(store: Store, library: Option<Library>, csdb: Csdb<F>, updates: PathBuf, pictures: PathBuf) -> Self {
        Keeper { store, library, assembly: Assembly::new(csdb.gap), csdb, updates, downloads: pictures.with_file_name(place::DOWNLOADS), index: Place(pictures.parent().unwrap_or(Path::new("")).into()).index(), pictures, read: HashMap::new(), updating: false, missing: vec![], recheck: true }
    }

    /// Checks for updates. Called every few seconds.
    pub fn look(&mut self, now: SystemTime) -> Vec<News> {
        let mut news = vec![];
        let zips: Vec<_> = fs::read_dir(&self.updates).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .filter_map(|p| { let m = p.metadata().ok()?; Some((p, m.modified().ok()?, m.len())) }).collect();
        for (p, when, size) in &zips {
            if self.read.get(p) == Some(&(*when, *size)) { continue }
            // A zip still being written fails here and is tried again next time.
            let Ok(found) = read_zip(p) else { continue };
            if found.is_none_or(|c| self.store.add(&c).is_ok()) { self.read.insert(p.clone(), (*when, *size)); self.recheck = true }
        }
        let updating = zips.iter().any(|(_, when, _)| now.duration_since(*when).unwrap_or_default() < QUIET);
        if updating != self.updating { self.updating = updating; news.push(News::Updating(updating)) }
        if updating || !self.library.as_ref().is_some_and(|l| l.connected()) { return news }

        let missing = self.find_missing();
        if missing != self.missing { self.missing = missing.clone(); news.push(News::Missing(missing)) }
        let recheck = std::mem::take(&mut self.recheck);
        if recheck { self.recover() }
        let has_disc = |s: &Store, v: &str| s.get::<Disc>("disc", v).is_some();
        let versions = self.store.versions();
        if let Some((newest, _)) = versions.first() {
            for (old, _) in versions[1..].iter().filter(|(v, _)| !has_disc(&self.store, v)) { let _ = self.store.fold(old, newest); }
            if !has_disc(&self.store, newest) { if self.make(newest).is_ok() { news.push(News::Disc(newest.clone())) } }
            // Lists can arrive after the disc was made.
            else if recheck && self.find_parties(newest) { news.push(News::Shelf) }
        }
        if recheck {
            self.remember_games();
            if let Some(l) = &self.library { fresh::tidy(&self.store, l, &self.downloads) }
        }
        news
    }

    /// Finds what the newest update brought when Assembly64 has already deleted its lists.
    fn recover(&mut self) {
        let Some(lib) = &self.library else { return };
        let installed: Vec<(String, String, SystemTime)> = lib.folders.keys().filter_map(|c| lib.installed(c).map(|(v, t)| (c.clone(), v, t))).collect();
        let Some(newest) = installed.iter().map(|i| i.1.clone()).max_by_key(|v| version_number(v)) else { return };
        for (collection, _, when) in installed.iter().filter(|i| i.1 == newest) {
            if self.store.has_list(&newest, collection) { continue }
            if let Some(c) = lib.list_from_library(collection) { let _ = self.store.add(&c); continue }
            if collection != GAMES { continue }
            // Games leave no list behind, so compare with what was there last time.
            let Some((before, old)) = self.store.get::<(String, Snapshot)>("games", "last") else { continue };
            if before == newest { continue }
            // If it was run before it arrived, saves and stars go by its number.
            let list = List::load(&self.store);
            let entries: Vec<Entry> = new_titles(&old, &lib.games_snapshot()).into_iter().flat_map(|(range, title)| {
                lib.game_groups(&range, &title).into_iter().map(|g| Entry { version: newest.clone(), collection: GAMES.into(), path: format!("{title}/{g}"), id: fresh::number(&list, Kind::Game, &title, &g), name: title.clone(), group: g, year: 0 }).collect::<Vec<_>>()
            }).collect();
            let _ = self.store.add(&Captured { version: newest.clone(), collection: GAMES.into(), seen: day(*when), entries });
        }
    }

    fn remember_games(&mut self) {
        let Some(lib) = &self.library else { return };
        let Some((version, _)) = lib.installed(GAMES) else { return };
        if self.store.get::<(String, Snapshot)>("games", "last").is_some_and(|(v, _)| v == version) { return }
        let _ = self.store.put("games", "last", &(version, lib.games_snapshot()));
    }

    fn find_missing(&self) -> Vec<String> {
        let mut missing = self.library.as_ref().filter(|l| l.connected()).map(|l| l.missing()).unwrap_or_default();
        let hidden = self.store.get::<Vec<String>>("settings", "hidden missing").unwrap_or_default();
        // A folder that has come back is worth a new warning if it goes again.
        let still: Vec<&String> = hidden.iter().filter(|h| missing.contains(h)).collect();
        if still.len() < hidden.len() && self.library.as_ref().is_some_and(|l| l.connected()) { let _ = self.store.put("settings", "hidden missing", &still); }
        missing.retain(|m| !hidden.contains(m));
        missing
    }

    /// Notes which competitions get a disc, and says whether that has changed.
    fn find_parties(&self, version: &str) -> bool {
        let found = competitions(&self.store.releases(version));
        self.store.get::<Vec<(i32, String)>>("competitions", version).unwrap_or_default() != found && self.store.put("competitions", version, &found).is_ok()
    }

    /// Makes a disc, or another one from the same update.
    pub fn make(&mut self, version: &str) -> Result<()> {
        let connected = |k: &Self| k.library.as_ref().is_some_and(|l| l.connected());
        if !connected(self) { bail!("the library isn't connected") }
        let all = self.store.releases(version);
        let today = self.store.versions().into_iter().find(|v| v.0 == version).context("no such update")?.1;
        let liked: HashSet<String> = self.store.all::<bool>("liked").into_iter().map(|l| l.0).collect();
        let seen = self.store.get::<Disc>("disc", version).unwrap_or_default().seen;
        let mut rng = Rng(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1));
        let mut disc = make_disc(&all, &liked, &seen, self, &today, &mut rng);
        self.add_from_charts(&mut disc, &mut rng);
        // If the drive went away meanwhile, everything looked empty.
        if !connected(self) { bail!("the library isn't connected") }
        self.find_parties(version);
        self.store.put("disc", version, &disc)
    }

    /// Makes a disk from one year of the library, instead of the one there was.
    pub fn make_old(&mut self, year: i32, index: &Path) -> Result<()> {
        let connected = |k: &Self| k.library.as_ref().is_some_and(|l| l.connected());
        const GONE: &str = "Connect the drive with your Assembly64 library to make a disk.";
        if !connected(self) { bail!(GONE) }
        let (index, all) = Index::look_at(index).and_then(|i| { let all = i.of_year(year)?; Ok((i, all)) }).context("Your library is still being read. Try again when that has finished.")?;
        let seen = self.store.get::<OldDisk>(OLD, &year.to_string()).map(|d| d.disc.seen).unwrap_or_default();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let (disc, releases) = choose(year, &all, &seen, &mut |id| index.to_run(id).unwrap_or_default(), &mut |r| self.has_files(r), &mut Rng(now.as_nanos() as u64));
        // If the drive went away meanwhile, everything looked empty.
        if !connected(self) { bail!(GONE) }
        if releases.is_empty() { bail!("There is nothing from {year} in your library that can be run.") }
        self.store.put(OLD, &year.to_string(), &OldDisk { made: now.as_millis() as u64, disc, releases })
    }

    /// Runs one CSDb request, if CSDb can be asked just now.
    fn try_csdb<T>(&mut self, ask: impl FnOnce(&mut Csdb<F>, &Store) -> Result<T>) -> Option<T> { ask(&mut self.csdb, &self.store).ok() }

    /// Notes whether Assembly64 has any files for a release and their format, and says whether that has changed.
    fn check_files(&mut self, r: &Release) -> bool {
        let r = &fresh::best(&self.store, self.library.as_ref(), r);
        if is_fresh(r) {
            let format = fresh::shelf(&self.downloads).format(r);
            // Nothing is known until its files have been fetched.
            if format.is_empty() || self.store.get::<bool>(fresh::empty(r), &r.key) == Some(false) && self.store.get::<String>("format", &r.key).as_ref() == Some(&format) { return false }
            return self.store.put("format", &r.key, &format).and_then(|_| self.store.put(fresh::empty(r), &r.key, &false)).is_ok()
        }
        let empty = !self.has_files(r);
        // With the drive unplugged, everything looks empty.
        let Some(l) = self.library.as_ref().filter(|l| l.connected()) else { return false };
        let data = empty && !l.memory(r, None).is_empty();
        let format = l.format(r);
        let was = |space| self.store.get::<bool>(space, &r.key);
        if was("empty") == Some(empty) && was("only data").unwrap_or(false) == data && self.store.get::<String>("format", &r.key).as_ref() == Some(&format) { return false }
        self.store.put("format", &r.key, &format).and_then(|_| self.store.put("only data", &r.key, &data)).and_then(|_| self.store.put("empty", &r.key, &empty)).is_ok()
    }

    /// Reads what was just released from the top, or reads on.
    fn check_fresh(&mut self, more: bool) -> Result<()> {
        let mut list = List::load(&self.store);
        let (page, read) = self.assembly.latest(&self.store, &self.csdb.fetch, if more { list.read } else { 0 })?;
        list.add(page, read, !more);
        // Files may have turned up since.
        for i in &list.items { let key = i.id.to_string(); if self.store.get::<bool>("absent", &key) == Some(true) { self.store.remove("absent", &key)? } }
        if !more { list.asked = now() }
        list.save(&self.store)
    }

    /// Asks for a chart if `ask`, and finds what is in it in the library.
    pub fn check_chart(&mut self, chart: Chart, ask: bool) -> Result<()> {
        let answer = ask.then(|| self.assembly.chart(&self.store, &self.csdb.fetch, chart)).transpose();
        let mut list = Listed::load(&self.store, chart);
        let result = answer.map(|a| if let Some(places) = a { list = Listed { asked: now(), places } });
        if let Ok(index) = Index::look_at(&self.index) {
            if list.asked == 0 { list = Listed::of_folder(&index, chart)? }
            else { list.find(&index, &self.store, chart)? }
        }
        // Files may have turned up on the server since.
        if ask && result.is_ok() { for p in &list.places { if let Some(id) = p.id { let key = id.to_string(); if self.store.has("absent", &key) { self.store.remove("absent", &key)? } } } }
        list.save(&self.store, chart)?;
        result
    }
    /// Looks for empty folders, which takes a while the first time on a slow drive. Says if that changed anything.
    fn check_chart_files(&self, chart: Chart) -> bool {
        let Some(library) = self.library.as_ref().filter(|l| l.connected()) else { return false };
        let mut list = Listed::load(&self.store, chart);
        // With the drive unplugged meanwhile, everything looked empty.
        list.without_empty(&mut |r| !library.files(r).is_empty()) && library.connected() && list.save(&self.store, chart).is_ok()
    }
    /// A demo from the charts, which aren't asked for again just for this.
    fn add_from_charts(&mut self, disc: &mut Disc, rng: &mut Rng) {
        let charts: Vec<(Chart, Listed)> = [Chart::Demos, Chart::OneFile].into_iter().map(|c| {
            if Listed::load(&self.store, c).places.is_empty() { let _ = self.check_chart(c, false); }
            (c, Listed::load(&self.store, c))
        }).collect();
        let taken: Vec<String> = disc.picks.iter().map(|p| p.key.clone()).collect();
        let Some(library) = self.library.clone() else { return };
        let Some((r, reason)) = charts::pick(&self.store, &charts, &taken, &mut |r| !library.files(r).is_empty(), rng) else { return };
        disc.picks.push(Pick { key: r.key.clone(), reason, ..Default::default() });
        disc.extra.push(r)
    }

    /// Gets one more file, and says whether that was the last thing to do.
    fn go_on_fetching(&mut self, f: &mut Fetching, tell: &impl Fn(News)) -> bool {
        let key = f.release.key.clone();
        let result = match f.step(&mut self.assembly, &self.store, &self.csdb.fetch, &self.downloads) {
            Ok(Some((at, of))) => { tell(News::Fetching { key, at, of }); return false }
            Ok(None) => { self.check_files(&f.release); Ok(()) }
            Err(e) => { if e.is::<Absent>() { let _ = self.store.put("absent", &key, &true); } Err(e.to_string()) }
        };
        tell(News::Looked(key.clone()));
        tell(News::Fetched { key, result });
        true
    }

    /// Finds the picture and details for a release on screen.
    fn show(&mut self, r: &Release) {
        let Some(id) = r.id.or_else(|| self.assembly.number(&self.store, &self.csdb.fetch, r)) else { return };
        // Competition results may already include the picture's address, but not the rating or whether AI was used.
        let known = self.details(id).and_then(|d| d.image_url);
        let url = known.or_else(|| self.store.get("picture", &id.to_string()));
        let Some((url, name)) = url.and_then(|u| screenshot_name(&u).map(|n| (u, n))) else { return };
        let file = self.pictures.join(&name);
        // A picture that couldn't be read is tried again another day.
        let today = day(SystemTime::now());
        if file.is_file() || self.store.get::<String>("bad picture", &name).is_some_and(|d| d == today) { return }
        let got = self.csdb.screenshot(&self.store, &url);
        if got.as_ref().is_err_and(|e| e.to_string().starts_with("not a picture")) { let _ = self.store.put("bad picture", &name, &today); }
        if let Ok(b) = got {
            let _ = fs::create_dir_all(&self.pictures);
            let part = file.with_extension("part");
            if fs::write(&part, b).is_ok() { let _ = fs::rename(part, file); }
        }
    }

    /// An entry whose number was just found can say which party on CSDb is open.
    fn guess(&self, open: &mut Option<(i32, String, Option<String>, u8)>, r: &Release) -> Option<LookUp> {
        let (year, name, version, tries) = open.as_mut()?;
        let this = competition(*year, name);
        if self.store.get::<u32>("party", &this).is_some() { *open = None; return None }
        let theirs = r.entries.iter().any(|e| holds_parties(&e.collection) && spot(&e.path).is_some_and(|s| competition(s.year, s.party) == this));
        if !theirs || *tries == 0 { return None }
        let id = r.id.or_else(|| known_number(&self.store, &r.key))?;
        *tries -= 1;
        Some(LookUp { party: Party::new(&self.store, *year, name, version.clone()), number: None, by_name: false, pasted: false, guessed: true, releases: vec![id] })
    }

    /// Asks CSDb one thing about a competition, and says whether that was the last.
    fn look_up(&mut self, l: &mut LookUp, tell: &impl Fn(News)) -> bool {
        let done = self.next_look_up(l, tell);
        if l.pasted { match &done {
            Ok(false) => {}
            d => tell(News::Linked { year: l.party.year, name: l.party.name.clone(), result: d.as_ref().map(|_| ()).map_err(|e| e.to_string()) }),
        } }
        done.unwrap_or(true)
    }
    fn next_look_up(&mut self, l: &mut LookUp, tell: &impl Fn(News)) -> Result<bool> {
        if let Some(id) = l.number.take() {
            let e = self.csdb.event(&self.store, id)?;
            // Two parties in different years may have the same name.
            let held = e.date.as_deref().and_then(|d| d.get(..4)?.parse::<i32>().ok());
            let other_year = held.is_some_and(|y| y != l.party.year);
            if l.by_name && other_year { l.by_name = false; return Ok(false) }
            // Places alone would match any party, and give everything the wrong title.
            if (l.pasted || l.guessed) && (other_year || !same_name(&e.name, &l.party.name)) { bail!("That is {}{}, not {} in {}.", e.name, held.map(|y| format!(" in {y}")).unwrap_or_default(), l.party.name, l.party.year) }
            self.store.put("party", &competition(l.party.year, &l.party.name), &e.id)?;
            for x in &e.entries { if let Some(u) = &x.image_url { let _ = self.store.put("picture", &x.id.to_string(), u); } }
            tell(l.party.entries(self.library.as_ref(), Some(&e)));
            return Ok(true)
        }
        let Some(id) = l.releases.pop() else {
            if l.pasted { bail!("CSDb doesn't say which party that release was at.") }
            return Ok(true)
        };
        match self.csdb.release(&self.store, id) {
            Ok(r) => l.number = r.1,
            Err(e) if l.pasted => return Err(e),
            Err(_) => {}
        }
        Ok(false)
    }

    /// Works until the window closes. CSDb is only asked about what is viewed, never the whole update.
    pub fn run(mut self, asks: Receiver<Ask>, tell: impl Fn(News)) {
        let mut show: VecDeque<Release> = VecDeque::new();
        let mut looked: Option<Instant> = None;
        let mut party: Option<LookUp> = None;
        let mut fetching: Option<Fetching> = None;
        // The competition that is open, if nothing says which it is on CSDb, and how many entries may still be tried.
        let mut unknown: Option<(i32, String, Option<String>, u8)> = None;
        loop {
            if looked.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                self.look(SystemTime::now()).into_iter().for_each(&tell);
                if looked.is_none() { tell(News::Checked) }
                looked = Some(Instant::now());
            }
            match asks.recv_timeout(if show.is_empty() && party.is_none() && fetching.is_none() { Duration::from_secs(5) } else { Duration::ZERO }) {
                Ok(Ask::Show(r)) => {
                    // Quick, so it doesn't wait its turn behind CSDb.
                    for x in &r { if self.check_files(x) { tell(News::Looked(x.key.clone())) } }
                    for x in r.into_iter().rev() { show.push_front(x) }
                    show.truncate(40)
                }
                Ok(Ask::Another(v)) => { let _ = self.make(&v); tell(News::Disc(v)) }
                Ok(Ask::Old { year, index }) => { let result = self.make_old(year, &index).map_err(|e| e.to_string()); tell(News::Old { year, result }) }
                Ok(Ask::Party { year, name, version }) => {
                    let p = Party::new(&self.store, year, &name, version);
                    tell(p.entries(self.library.as_ref(), None));
                    // CSDb comes later, and only for the last one opened.
                    let sure: Option<u32> = self.store.get("party", &competition(year, &name));
                    let number = sure.or_else(|| self.store.get("party", &name));
                    // The newest list is the likeliest to be right.
                    let mut releases: Vec<u32> = p.listed.iter().rev().filter_map(|r| r.id).take(3).collect();
                    releases.reverse();
                    unknown = (number.is_none() && releases.is_empty()).then(|| (year, name.clone(), p.version.clone(), 3));
                    party = Some(LookUp { by_name: sure.is_none() && number.is_some(), number, releases, pasted: false, guessed: false, party: p })
                }
                Ok(Ask::Link { year, name, version, link }) => {
                    let (number, releases) = match link { Linked::Event(n) => (Some(n), vec![]), Linked::Release(n) => (None, vec![n]) };
                    party = Some(LookUp { party: Party::new(&self.store, year, &name, version), number, by_name: false, pasted: true, guessed: false, releases })
                }
                Ok(Ask::Fresh { more }) => { let result = self.check_fresh(more).map_err(|e| e.to_string()); tell(News::Fresh(result)) }
                Ok(Ask::Chart(chart)) => { let result = self.check_chart(chart, true).map_err(|e| e.to_string()); tell(News::Chart { chart, result: Some(result) }); if self.check_chart_files(chart) { tell(News::Chart { chart, result: None }) } }
                Ok(Ask::FindCharts) => {
                    let moved = Index::look_at(&self.index).and_then(|i| shelf::find_again(&self.store, &|key| i.by_key(key))).unwrap_or_default();
                    if !moved.is_empty() { tell(News::Found(moved)) }
                    for chart in Chart::ALL {
                        let before = Listed::load(&self.store, chart);
                        if !Listed::wanted(&self.store, chart) || self.check_chart(chart, false).is_err() { continue }
                        self.check_chart_files(chart);
                        if Listed::load(&self.store, chart) != before { tell(News::Chart { chart, result: None }) }
                    }
                }
                Ok(Ask::Fetch(r)) => fetching = Some(Fetching::new(r)),
                Ok(Ask::Forget) => fetching = None,
                Ok(Ask::Library(l)) => { self.library = Some(l); self.recheck = true; looked = None }
                Ok(Ask::Move { home, from, to }) => {
                    let done = place::copy(&self.store, &from, &to).and_then(|_| self.store.reopen(&to.db())).and_then(|_| place::remember(&home, &to));
                    let to = match done {
                        Ok(()) => { (self.pictures, self.downloads, self.index) = (to.pictures(), to.downloads(), to.index()); Ok(to) }
                        Err(e) => { let _ = self.store.reopen(&from.db()); Err(format!("Nothing was moved: {e}")) }
                    };
                    tell(News::Moved { from, to })
                }
                Err(RecvTimeoutError::Disconnected) => return,
                // Somebody is waiting for these.
                Err(RecvTimeoutError::Timeout) => if let Some(f) = fetching.as_mut() { if self.go_on_fetching(f, &tell) { fetching = None } }
                    else if let Some(l) = party.as_mut() { if self.look_up(l, &tell) { party = None } }
                    else if let Some(r) = show.pop_front() { self.show(&r); if let Some(l) = self.guess(&mut unknown, &r) { party = Some(l) } tell(News::Looked(r.key)) }
            }
        }
    }
}

impl<F: Fetch> Source for Keeper<F> {
    fn details(&mut self, id: u32) -> Option<Details> {
        self.try_csdb(|c, s| c.release(s, id)).map(|r| r.0).or_else(|| remembered(&self.store, id))
    }
    fn has_files(&mut self, r: &Release) -> bool { self.library.as_ref().is_some_and(|l| !l.files(r).is_empty()) }
}
