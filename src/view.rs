//! The window: shows what the store knows and passes slow work to the worker.
use crate::{assembly::{known_number, numbers}, capture::day, charts::Chart, intros, csdb::{all_remembered, contact, known_event, linked, page, search_page, remembered, screenshot_name, set_contact, Csdb, Fetch}, discs::*, index::{plain, Competition, Found, Group, Item, Made, Query, MOST}, indexer::{self, Reader, Report, Search, Shared, Tell}, library::{self, Library}, model::*, note, party::{competition, Entrant}, place::{self, Place}, saves, shelf::{self, OldDisk, What}, sides::{is_disk, sides}, store::Store, titles::{self, named_by_csdb, place_of, Job, Titled}, ultimate::{self, Address, Trouble, Ultimate}, vice::{self, Monitor, Setup, Vice}, worker::{hide_missing, Ask, Keeper, News, Party}};
use anyhow::{Context, Result};
use slint::{ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, rc::{Rc, Weak}, sync::{atomic::{AtomicU16, AtomicU64, Ordering}, mpsc::{channel, Sender}, Arc, PoisonError}, time::{Duration, Instant, SystemTime}};

#[allow(clippy::all, dead_code)]
mod ui { slint::include_modules!(); }
pub use ui::{App as Window, Do, GroupList, Line, Page, Scan, Tile};
use ui::{Disk, DiskBox, FileRow, KindRow, Medium, Row, SetupRow, YearLink};

mod charts;
mod fresh;
mod game;
mod show;

/// Pictures kept in memory; the rest are read again when needed.
const PICTURES: usize = 300;
/// How long before asking about the same release again.
const ASK_AGAIN: Duration = Duration::from_secs(120);
/// Marks a tile that opens a game's versions.
const VERSIONS: &str = "versions of ";
/// The same, for a search result.
const FAMILY: &str = "family ";
/// Competitions shown above other results before the rest are asked for.
const SOME: usize = 5;
/// Competitions with fewer entries are folded away.
const SMALL: usize = 5;
/// How often to look whether an Ultimate that was off is back.
const LOOK_OUT: Duration = Duration::from_secs(5);
/// What the bar adds when a disk with saves was replaced.
const NEWER: &str = " (a newer version, so your old saves were set aside)";
/// Someone still typing isn't looking at the results yet.
const TYPING: Duration = Duration::from_millis(700);

#[derive(Clone, Default)]
struct Card { releases: Vec<Release>, reason: String, place: u32, /** In a chart. */ score: Option<f32>, new: bool, /** Of the same game, if it is worth saying. */ others: usize, /** GameBase's number for it, and which files are it, if a disk remembers that. */ game: Option<u32>, files: Vec<String> }

enum Player { Vice(Vice), Ultimate(Ultimate) }
struct Running { release: Release, player: Player, files: Vec<PathBuf>, disks: Vec<PathBuf>, /** The disk last asked for. */ index: usize, /** The disk that went in last. */ inside: usize, /** How many swaps have been asked for. */ swaps: usize, memory: Vec<PathBuf>, started: Instant }
/// Something to run, worked out from the library. The first `count` files are its disks, in order.
struct Chosen { release: Release, files: Vec<PathBuf>, count: usize, index: usize, /** Images of a memory expansion, and the one to use. */ memory: Vec<PathBuf>, image: Option<PathBuf>, setup: Setup, /** Its old saves were set aside when it was sent to the Ultimate. */ set_aside: bool }
impl Chosen { fn file(&self) -> &Path { &self.files[self.index] } }
/// Copies of a release's disks, and of the file to start with.
struct Copies { first: PathBuf, disks: Vec<PathBuf>, set_aside: bool }
/// Something for the Ultimate to do.
type Errand = Box<dyn FnOnce() + Send>;

pub struct View {
    pub window: Window,
    me: Weak<View>,
    store: Store,
    home: PathBuf,
    place: RefCell<Place>,
    library: RefCell<Option<Library>>,
    vice: RefCell<Option<PathBuf>>,
    ask: Sender<Ask>,
    what: RefCell<Option<What>>,
    back: RefCell<Vec<Step>>,
    /// Every release that has a tile, so a click can find it.
    known: RefCell<HashMap<String, Release>>,
    details: RefCell<HashMap<u32, Details>>,
    /// CSDb's numbers for releases whose key isn't one.
    numbers: RefCell<HashMap<String, u32>>,
    liked: RefCell<HashSet<String>>,
    starred: RefCell<HashSet<String>>,
    pictures: RefCell<HashMap<String, (Image, u64)>>,
    opened: Instant,
    /// By key and CSDb's number, because there is more to ask once that turns up.
    asked: RefCell<HashMap<(String, Option<u32>), Instant>>,
    wanted: RefCell<Vec<Release>>,
    picks: RefCell<Vec<Card>>,
    in_box: Rc<Rows>,
    in_party: Rc<Rows>,
    versions: Rc<Rows>,
    /// What was just released, and what the server said about each: its date, and whether AI was used.
    in_fresh: Rc<Rows>,
    in_charts: Rc<Rows>,
    /// Those that the server is being asked for.
    charting: RefCell<Vec<Chart>>,
    chart_trouble: RefCell<HashMap<&'static str, (String, Instant)>>,
    fresh_facts: RefCell<HashMap<String, (String, bool)>>,
    /// Why that list couldn't be checked.
    fresh_trouble: RefCell<String>,
    /// How many are shown, how many there should be if the server has them, and how many were known when it was last asked.
    fresh_count: Cell<usize>,
    fresh_wanted: Cell<usize>,
    fresh_had: Cell<usize>,
    awaited: RefCell<Option<fresh::Awaited>>,
    filter: RefCell<Filter>,
    running: RefCell<Option<Running>>,
    /// The monitor port of the VICE now running, so helpers for an earlier one stop.
    port: Arc<AtomicU16>,
    /// Goes up whenever something is started or stopped, so what the Ultimate says about anything earlier is ignored.
    turn: Cell<u64>,
    /// Waiting for the Ultimate to say whether it will run it.
    waiting: RefCell<Option<Chosen>>,
    /// Done one at a time and in order, or a late reset could stop what was started after it.
    errands: Sender<Errand>,
    /// The last one that something was to run on.
    last: RefCell<Option<Ultimate>>,
    /// The Ultimate didn't answer last time, so VICE is used without waiting for it.
    away: Cell<bool>,
    /// It is being asked whether it's back.
    looking_out: Cell<bool>,
    order: RefCell<Vec<(PathBuf, usize)>>,
    /// The release whose disks are being put in order.
    ordering: RefCell<Option<Release>>,
    /// Where its files were then. They may have been tidied away since.
    ordering_in: RefCell<PathBuf>,
    new_setup: RefCell<Setup>,
    timers: RefCell<Vec<Timer>>,
    /// Collections the warning is about.
    missing: RefCell<Vec<String>>,
    search: Sender<Search>,
    reader: Sender<Tell>,
    pub(crate) shared: Arc<Shared>,
    in_found: Rc<Lines>,
    in_group: RefCell<Rc<Listing>>,
    /// What the window has of that list, and of those that can be gone back to.
    group_lists: Rc<VecModel<GroupList>>,
    next_list: Cell<i32>,
    /// What the search page, the group page and the versions page should show.
    looking: RefCell<Option<Query>>,
    group: RefCell<Option<Query>>,
    family: RefCell<Option<Query>>,
    /// Where to return to when the search is cleared. There while a search is on.
    before: RefCell<Option<(Step, Vec<Step>)>>,
    typed: Cell<Option<Instant>>,
    /// The next results are for something newly typed.
    fresh: Cell<bool>,
    /// Collections read so far, and how many there are to read.
    reading: Cell<Option<(usize, usize)>>,
    in_years: Rc<Lines>,
    /// The year on the competitions page, or 0 for the newest, and what was found for it.
    year: Cell<i32>,
    of_year: RefCell<Vec<Competition>>,
    /// The competitions that the latest update brought entries for.
    newly: RefCell<Vec<String>>,
    has_competitions: Cell<bool>,
    /// Games are being given their years.
    dating: Cell<bool>,
    show: RefCell<Option<show::Show>>,
    /// How many shows there have been.
    number_opened: u64,
    shows: Cell<u64>,
    /// How many intros there are, and whether more are being looked for.
    intros: Cell<usize>,
    finding: Cell<bool>,
    watched: RefCell<Vec<Release>>,
    in_watched: Rc<Lines>,
    in_old: Rc<Lines>,
    games: game::Games,
    /// The versions on a game's page.
    in_game: Rc<Lines>,
    /// Years that an old disk can be made from, newest first.
    old_years: RefCell<Vec<i32>>,
    /// The small ones are shown too.
    unfolded: Cell<bool>,
    /// All competitions that match the search are shown.
    all_matches: Cell<bool>,
    titles: Sender<Job>,
    /// The latest job, so answers to earlier ones are ignored.
    job: Cell<u64>,
    /// What entries of the open competition turned out to be, by their folder.
    titled: RefCell<HashMap<String, Release>>,
    /// Entries of the open competition that its update list doesn't name.
    unsure: RefCell<Vec<Release>>,
    /// The entries of the competition being opened haven't arrived yet.
    opening: Cell<bool>,
}
/// A page to go back to, and the disk or list of releases that was open there.
#[derive(Clone)]
struct Step { page: Page, heading: SharedString, what: Option<What>, list: Option<Listed>, game: Option<Rc<game::Open>> }
/// A list of a group's, a year's or a maker's releases that was left open.
#[derive(Clone)]
struct Listed { q: Query, heading: SharedString, summary: SharedString, list: Rc<Listing> }
struct Listing { id: i32, /** Its next answer starts at the top. */ fresh: Cell<bool>, lines: Rc<Lines> }

/// Which group a row belongs to, and which of its cards it holds. A heading holds none.
type Span = (usize, Option<(usize, usize)>);

/// Rows of tiles, built only when they come on screen.
struct Rows { page: Page, /** There is a button for more at the end. */ more: Cell<bool>, view: Weak<View>, groups: RefCell<Vec<(String, Vec<Card>)>>, rows: RefCell<Vec<Span>>, notify: ModelNotify }
impl Rows {
    fn new(page: Page, view: &Weak<View>) -> Rc<Rows> { Rc::new(Rows { page, more: Cell::default(), view: view.clone(), groups: RefCell::default(), rows: RefCell::default(), notify: ModelNotify::default() }) }
    fn set(&self, groups: Vec<(String, Vec<Card>)>, columns: usize) { *self.groups.borrow_mut() = groups; self.lay_out(columns) }
    fn lay_out(&self, columns: usize) {
        let mut rows = vec![];
        for (g, (header, cards)) in self.groups.borrow().iter().enumerate() {
            if !header.is_empty() { rows.push((g, None)) }
            rows.extend((0..cards.len()).step_by(columns.max(1)).map(|a| (g, Some((a, (a + columns.max(1)).min(cards.len()))))));
        }
        *self.rows.borrow_mut() = rows;
        self.notify.reset();
    }
    /// Redraws rows showing a release that passes the test.
    fn refresh(&self, about: impl Fn(&Release) -> bool) {
        let hit: Vec<usize> = {
            let groups = self.groups.borrow();
            self.rows.borrow().iter().enumerate().filter(|(_, (g, span))| span.is_some_and(|(a, b)| groups[*g].1[a..b].iter().any(|c| c.releases.iter().any(&about)))).map(|(i, _)| i).collect()
        };
        for i in hit { self.notify.row_changed(i) }
    }
}
impl Model for Rows {
    type Data = Row;
    fn row_count(&self) -> usize { self.rows.borrow().len() + self.more.get() as usize }
    fn row_data(&self, i: usize) -> Option<Row> {
        if self.more.get() && i == self.rows.borrow().len() { return Some(Row { more: true, ..Default::default() }) }
        let (g, span) = *self.rows.borrow().get(i)?;
        let groups = self.groups.borrow();
        let (header, cards) = groups.get(g)?;
        Some(match span {
            None => Row { header: header.into(), ..Default::default() },
            Some((a, b)) => { let v = self.view.upgrade()?; Row { tiles: list(cards[a..b].iter().map(|c| v.tile(c, self.page)).collect()), ..Default::default() } }
        })
    }
    fn model_tracker(&self) -> &dyn ModelTracker { &self.notify }
}

enum Shown { Old(i32, OldDisk), Heading(String), Party(Competition), More(String), Group(Group), Item(Item), Made(Made), /** On a game's page, with what to call it. */ Version(Item, &'static str) }

/// What a search found, one line each.
struct Lines { page: Page, view: Weak<View>, lines: RefCell<Vec<Shown>>, notify: ModelNotify }
impl Lines {
    fn new(page: Page, view: &Weak<View>) -> Rc<Lines> { Rc::new(Lines { page, view: view.clone(), lines: RefCell::default(), notify: ModelNotify::default() }) }
    fn set(&self, lines: Vec<Shown>) { *self.lines.borrow_mut() = lines; self.notify.reset() }
    fn refresh(&self, about: impl Fn(&Shown) -> bool) {
        let hit: Vec<usize> = self.lines.borrow().iter().enumerate().filter(|(_, l)| about(l)).map(|(i, _)| i).collect();
        for i in hit { self.notify.row_changed(i) }
    }
}
impl Model for Lines {
    type Data = Line;
    fn row_count(&self) -> usize { self.lines.borrow().len() }
    fn row_data(&self, at: usize) -> Option<Line> {
        let (v, lines) = (self.view.upgrade()?, self.lines.borrow());
        Some(match lines.get(at)? {
            Shown::Heading(h) => Line { header: h.into(), ..Default::default() },
            Shown::Party(c) => {
                let what = What::Party { year: c.year, name: c.name.clone(), version: None };
                let kinds = c.kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", ");
                Line { party: id_of(&what), title: c.name.as_str().into(), fresh: v.newly.borrow().contains(&competition(c.year, &c.name)), count: entries(c.entries).into(), kind: kinds.into(), liked: shelf::starred(&v.store, &what), ..Default::default() }
            }
            Shown::Old(year, d) => Line {
                party: id_of(&What::Old(*year)), title: year.to_string().into(), liked: shelf::starred(&v.store, &What::Old(*year)),
                count: shelf::pretty(&day(SystemTime::UNIX_EPOCH + Duration::from_millis(d.made))).into(),
                kind: d.releases.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ").into(), ..Default::default()
            },
            Shown::More(t) => Line { more: t.into(), ..Default::default() },
            Shown::Group(g) => Line { group: g.name.as_str().into(), count: plural(g.releases, "release").into(), liked: v.liked.borrow().contains(&g.name), ..Default::default() },
            shown @ (Shown::Item(i) | Shown::Made(Made { item: i, .. }) | Shown::Version(i, _)) => {
                let every = (i.versions > 1).then(|| format!("{FAMILY}{}", i.family));
                let game = if let Shown::Made(m) = shown { Some(m.game) } else { None };
                let mut tile = v.tile_for(&Card { releases: vec![i.release.clone()], ..Default::default() }, self.page, every.as_deref(), game);
                let beside = if matches!(self.page, Page::Found | Page::Group) { v.beside(every.as_deref().unwrap_or(&i.release.key), game, &i.release, tile.has_image) } else { Line::default() };
                // One version having no files says nothing about the others.
                if let Some(key) = every { (tile.key, tile.versions, tile.empty, tile.group) = (key.into(), i.versions as i32, false, "".into()) }
                if game.is_some() { tile.key = game::known_as("", game).into() }
                let kind = match shown { Shown::Made(m) => m.why.as_str(), Shown::Version(_, says) => says, _ => i.release.kind.label() };
                Line { kind: kind.into(), tile, ..beside }
            }
        })
    }
    fn model_tracker(&self) -> &dyn ModelTracker { &self.notify }
}

fn list<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }
fn names<S: AsRef<str>>(v: impl IntoIterator<Item = S>) -> ModelRc<SharedString> { list(v.into_iter().map(|s| s.as_ref().into()).collect()) }
fn id_of(w: &What) -> SharedString { serde_json::to_string(w).unwrap_or_default().into() }
fn file_name(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().into_owned() }
fn today() -> String { day(SystemTime::now()) }
fn entries(n: usize) -> String { format!("{n} {}", if n == 1 { "entry" } else { "entries" }) }
fn plural(n: usize, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }

thread_local! { static VIEW: RefCell<Weak<View>> = RefCell::default(); }
static OPENED: AtomicU64 = AtomicU64::new(0);
/// Runs something in the window's own thread, unless the window that asked has been closed.
fn tell(number: u64, f: impl FnOnce(Rc<View>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || if let Some(v) = VIEW.with(|v| v.borrow().upgrade()).filter(|v| v.number_opened == number) { f(v) });
}

/// Opens the app. `home` is where Assembly64 keeps its settings, `place` is ours.
pub fn open<F: Fetch + Send + 'static>(home: &Path, place: Place, fetch: F, gap: Duration) -> Result<Rc<View>> {
    let file = place.db();
    let store = Store::open(&file).context("can't open the app's own data")?;
    // It is tried again next time, and nothing is lost meanwhile.
    let _ = shelf::bring_up_to_date(&store);
    let library = match store.get::<PathBuf>("settings", "library") {
        Some(root) => Some(Library { root, folders: library::folders(home) }),
        None => Library::detect(home),
    };
    let bin = store.get("settings", "vice").or_else(|| vice::find(home));
    let (ask, asks) = channel();
    let mut keeper = Keeper::new(Store::open(&file)?, library.clone(), Csdb::new(fetch, gap), home.join(".assembly64/tmp"), place.pictures());
    keeper.assembly.lock = Some(place::asking(home));
    let ((search, searches), (reader, told), shared) = (channel(), channel(), Arc::new(Shared::default()));
    let index = Reader { db: file, library: library.clone(), file: place.index(), shared: shared.clone() };
    let (titles, jobs) = channel();
    let (errands, to_do) = channel::<Errand>();
    std::thread::spawn(move || to_do.into_iter().for_each(|e| e()));
    let window = Window::new()?;
    // Slint can't call back while the processor draws, and that's the only sign it gives.
    window.set_slow_drawing(window.window().set_rendering_notifier(|_, _| {}).is_err());
    let number_opened = OPENED.fetch_add(1, Ordering::SeqCst);
    let v = Rc::new_cyclic(|me| View {
        number_opened, window, me: me.clone(), home: home.into(), place: RefCell::new(place), library: RefCell::new(library), vice: RefCell::new(bin), ask,
        what: RefCell::default(), back: RefCell::default(), known: RefCell::default(),
        details: RefCell::new(all_remembered(&store)), numbers: RefCell::new(numbers(&store)),
        liked: RefCell::new(store.all::<bool>("liked").into_iter().map(|l| l.0).collect()),
        starred: RefCell::new(store.all::<Release>(shelf::RELEASES).into_iter().map(|l| l.0).collect()),
        pictures: RefCell::default(), opened: Instant::now(), asked: RefCell::default(), wanted: RefCell::default(), picks: RefCell::default(),
        in_box: Rows::new(Page::Box, me), in_party: Rows::new(Page::Tiles, me), versions: Rows::new(Page::Versions, me),
        in_charts: Rows::new(Page::Charts, me), charting: RefCell::default(), chart_trouble: RefCell::default(),
        in_fresh: Rows::new(Page::Fresh, me), fresh_facts: RefCell::default(), fresh_trouble: RefCell::default(), fresh_count: Cell::default(), fresh_wanted: Cell::default(), fresh_had: Cell::default(), awaited: RefCell::default(),
        filter: RefCell::new(Filter { recent: true, ..Default::default() }),
        running: RefCell::default(), port: Arc::default(), turn: Cell::default(), waiting: RefCell::default(), errands, last: RefCell::default(), away: Cell::default(), looking_out: Cell::default(), order: RefCell::default(), ordering: RefCell::default(), ordering_in: RefCell::default(), new_setup: RefCell::default(), timers: RefCell::default(), missing: RefCell::default(),
        search, reader, shared, in_found: Lines::new(Page::Found, me), in_group: RefCell::new(Rc::new(Listing { id: 0, fresh: Cell::default(), lines: Lines::new(Page::Group, me) })), group_lists: Rc::default(), next_list: Cell::new(1),
        looking: RefCell::default(), group: RefCell::default(), family: RefCell::default(), before: RefCell::default(), typed: Cell::default(), fresh: Cell::default(), reading: Cell::default(),
        show: RefCell::default(), shows: Cell::default(), intros: Cell::default(), finding: Cell::default(), watched: RefCell::default(), in_watched: Lines::new(Page::Show, me),
        dating: Cell::default(), in_old: Lines::new(Page::Old, me), games: Default::default(), in_game: Lines::new(Page::Game, me), old_years: RefCell::default(),
        in_years: Lines::new(Page::Competitions, me), year: Cell::default(), of_year: RefCell::default(), newly: RefCell::default(), has_competitions: Cell::default(), unfolded: Cell::default(), all_matches: Cell::default(),
        titles, job: Cell::default(), titled: RefCell::default(), unsure: RefCell::default(), opening: Cell::default(), store,
    });
    VIEW.with(|x| *x.borrow_mut() = Rc::downgrade(&v));
    v.connect();
    v.start_timers();
    // Saves from a game that was still running when the app closed.
    if let Err(e) = saves::settle(&v.store, &v.place.borrow()) { v.say(&e.to_string()) }
    v.show_setups();
    v.draw_old();
    v.prepare_show_page();
    v.prepare_games();
    v.show_shelf("");
    match v.newest() {
        Some(n) => v.show(n),
        None => v.say_empty("Looking for updates…", ""),
    }
    std::thread::spawn(move || keeper.run(asks, |n| tell(number_opened, move |v| v.news(n))));
    let (at, about) = (index.file.clone(), index.shared.clone());
    std::thread::spawn(move || indexer::answer(at, about, searches, |r| tell(number_opened, move |v| v.report(r))));
    std::thread::spawn(move || index.run(told, |r| tell(number_opened, move |v| v.report(r))));
    std::thread::spawn(move || titles::run(jobs, |n, t| tell(number_opened, move |v| v.title(n, t))));
    v.ask_for(Query::Year(0));
    v.ask_for(Query::OldYears);
    v.ask_for(Query::Intros);
    Ok(v)
}

impl View {
    /// Closes VICE and keeps anything saved. An Ultimate carries on, because nothing there is lost by it.
    pub fn close(&self) {
        let elsewhere = self.running.borrow().as_ref().is_some_and(|r| matches!(r.player, Player::Ultimate(_)));
        if elsewhere { self.running.borrow_mut().take(); }
        if let Some(s) = self.show.borrow_mut().as_mut() { s.on = None }
        self.window.set_on_ultimate(false);
        self.stop()
    }

    /// Moves everything the app keeps. The window waits, so nothing is written to the old folder meanwhile.
    pub fn move_to(&self, picked: &Path) {
        self.stop();
        if !self.window.get_status().is_empty() { return } // a save couldn't be written; the bar says why
        let from = self.place.borrow().clone();
        match place::choose(&from, picked) {
            Ok(to) => { self.window.set_moving(true); self.shared.settled.store(false, Ordering::SeqCst); let _ = self.ask.send(Ask::Move { home: self.home.clone(), from, to }); }
            Err(e) => self.window.set_settings_message(e.to_string().into()),
        }
    }

    fn connect(&self) {
        let w = &self.window;
        // Each callback finds the window again, so nothing keeps it alive after closing.
        macro_rules! on { ($on:ident, |$v:ident $(, $a:ident)*| $body:expr) => { { let me = self.me.clone(); w.$on(move |$($a),*| if let Some($v) = me.upgrade() { $body }) } } }
        macro_rules! act { ($on:ident, |$v:ident $(, $a:ident)*| $body:expr) => { { let me = self.me.clone(); w.global::<Do>().$on(move |$($a),*| if let Some($v) = me.upgrade() { $body }) } } }
        act!(on_run, |v, key| v.click(&key));
        act!(on_run_with, |v, key, setup| {
            let release = v.made_here(&key).map_or_else(|| key.to_string(), |m| m.item.release.key);
            let _ = vice::choose_for_release(&v.store, &release, &setup);
            if !v.run_made(&key) { v.run(&key, v.game_file(&key)) }
        });
        act!(on_visit, |v, key| {
            let made = v.made_here(&key).map(|m| m.item.release.key);
            let key = made.as_deref().unwrap_or(key.strip_prefix(VERSIONS).unwrap_or(&key));
            let id = v.known.borrow().get(key).and_then(|r| v.number(r));
            if let Some(id) = id { v.browse("release", id) }
        });
        act!(on_star, |v, key| v.star(&key));
        act!(on_like, |v, group| v.like(&group));
        on!(on_search_shelf, |v, t| { v.show_shelf(&t); v.look_for(&t) });
        act!(on_open_group, |v, name| v.open_group(&name));
        act!(on_open_game, |v, key| v.open_game(&key));
        act!(on_open_one, |v, key, id| v.open_one(&key, id));
        act!(on_look, |v, key, i| v.look_at_cover(&key, i as usize));
        on!(on_choose_gamebase, |v| v.choose(true, |v, p| v.use_gamebase(&p)));
        on!(on_remove_gamebase, |v| v.remove_gamebase());
        on!(on_run_game, |v| v.run_game());
        on!(on_choose_game, |v, id| v.choose_game(id));
        on!(on_not_this_game, |v| v.not_this_game());
        on!(on_all_game_versions, |v| v.all_game_versions());
        on!(on_open_paper, |v, i| v.open_paper(i));
        on!(on_open_near, |v, id| v.open_near(id));
        on!(on_find_maker, |v, name| v.find_maker(&name));
        on!(on_look_at, |v, i| v.look_at(i as usize));
        on!(on_step_look, |v, by| v.step_look(by));
        on!(on_stop_looking, |v| v.window.set_looking(false));
        on!(on_set_found_kind, |v, k| { v.window.set_found_kind(k); let t = v.window.get_shelf_search(); v.look_for(&t) });
        on!(on_set_group_kind, |v, k| { v.window.set_group_kind(k); 
            let (year, name) = (match &*v.group.borrow() { Some(Query::From { year, .. }) => Some(*year), _ => None }, v.window.get_group_heading());
            match year { Some(y) => v.look_at_year(y, MOST), None => v.look_at_group(&name) }
        });
        act!(on_all_versions, |v, name| { let q = Query::Title(name.into()); *v.family.borrow_mut() = Some(q.clone()); v.ask_for(q) });
        on!(on_open_old, |v| v.open_old());
        on!(on_make_old, |v, year| v.make_old(year));
        on!(on_browse_year, |v, year| {
            v.show_group_page(&format!("Everything from {year}"));
            v.look_at_year(year, MOST)
        });
        on!(on_surprise, |v| v.surprise());
        on!(on_open_show, |v| v.open_show());
        on!(on_open_charts, |v| v.open_charts());
        on!(on_check_chart, |v| v.check_chart());
        on!(on_set_chart, |v, n| v.set_chart(n));
        on!(on_open_fresh, |v| v.open_fresh());
        on!(on_check_fresh, |v| v.check_fresh(false));
        on!(on_set_fresh_kind, |v, k| v.set_fresh_kind(k));
        on!(on_play_show, |v| v.play_show());
        on!(on_next_intro, |v| v.next_intro());
        on!(on_stay, |v| v.stay());
        on!(on_set_show_time, |v, t| v.set_show_time(&t));
        on!(on_open, |v, id| if let Ok(what) = serde_json::from_str(&id) { v.show(what) });
        on!(on_visit_party, |v| {
            let id = match &*v.what.borrow() { Some(What::Party { year, name, .. }) => v.on_csdb(*year, name), _ => None };
            if let Some(id) = id { v.browse("event", id) }
        });
        on!(on_add_link, |v, text| v.add_link(&text));
        on!(on_find_party, |v| if let Some(What::Party { name, .. }) = v.what.borrow().as_ref() { v.open_page(&search_page(name)) });
        act!(on_open_party, |v, id| if let Ok(what) = serde_json::from_str(&id) { v.step_to(what) });
        act!(on_star_party, |v, id| match serde_json::from_str(&id) {
            Ok(What::Party { year, name, .. }) => v.star_party(year, &name),
            Ok(What::Old(year)) => { let _ = shelf::star_old(&v.store, year); v.draw_old(); v.show_shelf_again() }
            _ => {}
        });
        act!(on_show_more, |v| match v.window.get_page() {
            Page::Found => { v.all_matches.set(true); v.search_again() }
            Page::Group => v.show_all_of_year(),
            Page::Fresh => v.more_fresh(),
            _ => { v.unfolded.set(!v.unfolded.get()); v.draw_year() }
        });
        on!(on_open_competitions, |v| v.open_competitions());
        on!(on_set_year, |v, y| { v.year.set(y); v.unfolded.set(false); v.window.set_year_stamp(v.window.get_year_stamp() + 1); v.ask_for(Query::Year(y)) });
        on!(on_back, |v| v.go_back());
        on!(on_another, |v| if let Some(What::Old(year)) = *v.what.borrow() { v.make_old(year) } else if let Some(What::Mixed(version)) = v.what.borrow().clone() {
            if !v.connected() { return v.say("Connect the drive with your Assembly64 library to make another disk.") }
            v.window.set_busy(true);
            let _ = v.ask.send(Ask::Another(version));
        });
        on!(on_star_disc, |v| v.star_disc());
        on!(on_open_box_page, |v| v.open_box());
        on!(on_set_filter, |v, kind, recent, hide| {
            { let mut f = v.filter.borrow_mut(); (f.kind, f.recent, f.hide_ai) = (Kind::ALL.get((kind - 1) as usize).copied().filter(|_| kind > 0), recent, hide); }
            v.window.set_kind(kind); v.window.set_recent(recent); v.window.set_hide_ai(hide);
            v.fill_box()
        });
        on!(on_search_box, |v, t| { v.filter.borrow_mut().text = t.into(); v.fill_box() });
        on!(on_cols_changed, |v, n| for r in [&v.in_box, &v.in_party, &v.versions, &v.in_fresh, &v.in_charts] { r.lay_out(n as usize) });
        on!(on_play_file, |v, i| v.play_file(i as usize));
        on!(on_play_memory, |v, i| v.play_memory(i as usize));
        on!(on_play_setup, |v, name| {
            let Some((key, file)) = v.running.borrow().as_ref().map(|r| (r.release.key.clone(), r.files[r.index].clone())) else { return };
            let _ = vice::choose_for_release(&v.store, &key, &name);
            v.run(&key, Some(file))
        });
        on!(on_type_run, |v| { v.window.set_can_type_run(false); v.monitor(|m| m.type_run(), |_, _| ()) });
        on!(on_close_vice, |v| v.stop());
        on!(on_fix_disks, |v| v.fix_disks());
        on!(on_toggle_disk, |v, i| v.toggle_disk(i as usize));
        on!(on_save_disks, |v, automatic| v.save_disks(automatic));
        on!(on_hide_missing, |v| if hide_missing(&v.store, &v.missing.borrow()).is_ok() { v.window.set_missing("".into()) });
        on!(on_open_web, |v, address| v.open_page(&address));
        on!(on_open_settings, |v| { v.window.set_settings_message("".into()); v.window.set_email_message("".into()); v.window.set_ultimate_message("".into()); v.go(Page::Settings) });
        on!(on_save_email, |v, t| match set_contact(&v.store, &t) {
            Ok(()) => { v.asked.borrow_mut().clear(); v.window.set_email(contact(&v.store).unwrap_or_default().into()); v.window.set_email_message("Saved".into()) }
            Err(e) => v.window.set_email_message(e.to_string().into()),
        });
        on!(on_save_ultimate, |v, host, password| v.save_ultimate(&host, &password));
        on!(on_choose_instead, |v, name| { let _ = vice::choose_instead(&v.store, &name); v.window.set_instead(name) });
        on!(on_find_ultimate, |v| v.find_ultimate());
        on!(on_remove_setup, |v, name| { let _ = vice::remove_setup(&v.store, &name); v.show_setups() });
        on!(on_kind_setup, |v, kind, name| if kind == vice::TAPES { let _ = vice::choose_for_tapes(&v.store, &name); } else if let Some(k) = Kind::ALL.into_iter().find(|k| k.label() == kind.as_str()) { let _ = vice::choose_for_kind(&v.store, k, &name); });
        let me = self.me.clone();
        w.on_add_setup(move |name| me.upgrade().is_some_and(|v| v.add_setup(&name)));
        on!(on_choose_library, |v| v.choose(true, |v, p| {
            let _ = v.store.put("settings", "library", &p);
            let folders = dirs::home_dir().map(|h| library::folders(&h)).unwrap_or_default();
            let l = Library { root: p, folders };
            *v.library.borrow_mut() = Some(l.clone());
            let _ = v.ask.send(Ask::Library(l.clone()));
            let _ = v.reader.send(Tell::Library(l));
            v.show_setups()
        }));
        on!(on_choose_vice, |v| v.choose(true, |v, p| match [p.join("bin"), p].into_iter().find(|d| d.join("x64sc").is_file()) {
            Some(bin) => { let _ = v.store.put("settings", "vice", &bin); *v.vice.borrow_mut() = Some(bin); v.window.set_settings_message("".into()); v.show_setups(); v.draw_note() }
            None => v.window.set_settings_message("There is no x64sc in that folder. Choose the VICE folder itself.".into()),
        }));
        on!(on_choose_place, |v| v.choose(true, |v, p| v.move_to(&p)));
        on!(on_choose_config, |v| v.choose(false, |v, p| { v.window.set_new_config(file_name(&p).into()); v.new_setup.borrow_mut().config = Some(p) }));
        on!(on_choose_cartridge, |v| v.choose(false, |v, p| { v.window.set_new_cartridge(file_name(&p).into()); v.new_setup.borrow_mut().cartridge = Some(p) }));

        w.set_kinds(names(std::iter::once("All").chain(Kind::ALL.iter().map(|k| k.label()))));
        w.set_box_rows(self.in_box.clone().into());
        w.set_tile_rows(self.in_party.clone().into());
        w.set_version_rows(self.versions.clone().into());
        w.set_fresh_rows(self.in_fresh.clone().into());
        w.set_chart_rows(self.in_charts.clone().into());
        w.set_chart_names(names(Chart::ALL.iter().map(|c| c.label())));
        w.set_found_lines(self.in_found.clone().into());
        w.set_group_lists(self.group_lists.clone().into());
        w.set_year_lines(self.in_years.clone().into());
        w.set_old_lines(self.in_old.clone().into());
        w.set_watched_lines(self.in_watched.clone().into());
        w.set_game_lines(self.in_game.clone().into());
        w.set_email(contact(&self.store).unwrap_or_default().into());
    }

    fn start_timers(&self) {
        let (quit, looks, back) = (Timer::default(), Timer::default(), Timer::default());
        let me = self.me.clone();
        back.start(TimerMode::Repeated, LOOK_OUT, move || if let Some(v) = me.upgrade() { if v.away.get() { v.look_out() } });
        // So that even the first Run needn't wait.
        self.look_out();
        let me = self.me.clone();
        quit.start(TimerMode::Repeated, Duration::from_millis(500), move || if let Some(v) = me.upgrade() { v.notice_quit() });
        let me = self.me.clone();
        // Tiles ask as they are drawn; send those together.
        looks.start(TimerMode::Repeated, Duration::from_millis(250), move || if let Some(v) = me.upgrade() {
            v.ask_about_games();
            v.show_new_pictures();
            // Until the results of a search arrive, what is on screen is from the one before it.
            if v.typed.get().is_some_and(|t| t.elapsed() < TYPING) || v.fresh.get() && v.looking.borrow().is_some() { return }
            let w = v.wanted.take();
            if !w.is_empty() { let _ = v.ask.send(Ask::Show(w)); }
        });
        let me = self.me.clone();
        // Tiles still waiting for a picture ask again now and then.
        let again = Timer::default();
        again.start(TimerMode::Repeated, ASK_AGAIN + Duration::from_secs(5), move || if let Some(v) = me.upgrade() { v.redraw(|r| v.detail(r).is_none_or(|d| d.image_url.is_some())) });
        let me = self.me.clone();
        let show = Timer::default();
        show.start(TimerMode::Repeated, Duration::from_millis(250), move || if let Some(v) = me.upgrade() { v.tick() });
        *self.timers.borrow_mut() = vec![quit, looks, back, again, show];
    }

    fn news(&self, n: News) {
        match n {
            News::Moved { from, to } => {
                // Wait until the index isn't being written, but not here, or the window would freeze.
                let (shared, asker) = (self.shared.clone(), self.number_opened);
                std::thread::spawn(move || {
                    drop(shared.busy.lock().unwrap_or_else(PoisonError::into_inner));
                    tell(asker, move |v| v.finish_move(from, to))
                });
            }
            News::Missing(names) => {
                let more = names.len().saturating_sub(4);
                let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
                self.window.set_missing(shown.into());
                *self.missing.borrow_mut() = names
            }
            News::Old { year, result } => {
                let w = &self.window;
                w.set_busy(false);
                self.draw_old();
                if let Err(e) = result { return self.say(&e) }
                // Anyone who has gone elsewhere is left there.
                if w.get_page() == Page::Old { self.step_to(What::Old(year)) }
                else if *self.what.borrow() == Some(What::Old(year)) { self.fill_old(year); w.set_disc_starred(false) }
            }
            News::Found(all) => self.remember(all.iter()),
            News::Chart { chart, result } => self.checked_chart(chart, result),
            News::Fresh(result) => self.checked_fresh(result),
            News::Fetching { key, at, of } => self.still_fetching(&key, at, of),
            News::Fetched { key, result } => self.fetched(&key, result),
            News::Shelf => self.show_shelf_again(),
            News::Updating(on) => {
                self.window.set_updating(on);
                if on { self.shared.settled.store(false, Ordering::SeqCst) } else { self.settle() }
            }
            News::Checked => { self.settle(); if self.what.borrow().is_none() {
                if self.library.borrow().is_none() { self.say_empty("Assembly64 isn't set up on this computer", "This app shows what Assembly64 has downloaded. If you do have it, choose its library folder in Settings.") }
                else if !self.connected() { self.say_empty("Your library isn't connected", "Connect the drive that Assembly64 downloads to.") }
                else if self.window.get_updating() { self.say_empty("Your first disk is on its way", "It will appear when Assembly64 has finished updating.") }
                else { self.say_empty("No disks yet", "Your first disk will appear after Assembly64 next updates.") }
            } }
            News::Disc(version) => {
                self.window.set_busy(false);
                self.show_shelf_again();
                // Some of it may have just arrived.
                if self.window.get_page() == Page::Fresh { self.draw_fresh() }
                let here = What::Mixed(version);
                let (first, open) = { let w = self.what.borrow(); (w.is_none(), *w == Some(here.clone())) };
                let page = self.window.get_page();
                if open && page != Page::Mixed {
                    // Change the disc without leaving the page being used.
                    if let What::Mixed(version) = &here { self.fill_mixed(version, self.store.get("disc", version).unwrap_or_default()) }
                    self.window.set_disc_starred(shelf::starred(&self.store, &here));
                } else if open || (first && !self.reading_a_list()) {
                    let (searching, back, looking) = (self.before.borrow().is_some(), self.back.borrow().clone(), self.looking.borrow().clone());
                    self.show(here);
                    if searching {
                        // It is there when the search is cleared.
                        *self.before.borrow_mut() = Some((self.here(), vec![]));
                        *self.back.borrow_mut() = back;
                        *self.looking.borrow_mut() = looking;
                        self.window.set_page(page)
                    }
                    else if matches!(page, Page::Settings | Page::Competitions | Page::Old | Page::Show | Page::Fresh | Page::Charts) { self.go(page) }
                }
            }
            News::Looked(key) => {
                if let Some(n) = known_number(&self.store, &key) { self.numbers.borrow_mut().insert(key.clone(), n); }
                let id = self.known.borrow().get(&key).and_then(|r| self.number(r));
                if let Some((id, d)) = id.and_then(|i| Some((i, remembered(&self.store, i)?))) { self.details.borrow_mut().insert(id, d); }
                self.redraw(|r| r.key == key)
            }
            News::Linked { year, name, result } => {
                if !matches!(&*self.what.borrow(), Some(What::Party { year: y, name: n, .. }) if (*y, n) == (year, &name)) { return }
                self.link_state(false, &result.err().unwrap_or_default())
            }
            News::Party { year, name, compos } => {
                let updated = match &*self.what.borrow() { Some(What::Party { year: y, name: n, version }) if (*y, n) == (year, &name) => version.is_some(), _ => return };
                self.opening.set(false);
                let (all, new) = compos.iter().flat_map(|c| &c.1).fold((0, 0), |(a, n), e| (a + 1, n + e.new as usize));
                self.remember(compos.iter().flat_map(|c| c.1.iter().map(|e| &e.release)));
                self.window.set_summary(if !self.connected() { "Connect the drive with your Assembly64 library to see what was entered.".into() }
                    else if updated { format!("{} in your library, {new} of them new in the latest update", entries(all)) } else { format!("{} in your library", entries(all)) }.into());
                let unsure: Vec<Release> = compos.iter().flat_map(|c| &c.1).filter(|e| !e.listed).map(|e| e.release.clone()).collect();
                let card = |e: Entrant| {
                    let mut r = e.release;
                    // Titles already found stay.
                    if let Some(t) = self.titled.borrow().get(&place_of(&r)).filter(|_| !e.listed) { r = named_by_csdb(t.clone(), &r) }
                    Card { releases: vec![r], place: e.place, new: e.new, ..Default::default() }
                };
                let groups: Vec<(String, Vec<Card>)> = compos.into_iter().map(|(c, e)| (c, e.into_iter().map(card).collect())).collect();
                let shown: Vec<&Release> = groups.iter().flat_map(|g| &g.1).map(|c| &c.releases[0]).collect();
                self.remember(shown.iter().copied());
                self.now_known_as(shown.iter().map(|r| (place_of(r), *r, None)).collect());
                let there = self.on_csdb(year, &name).is_some();
                self.window.set_party_on_csdb(there);
                // With a number for any entry, the keeper finds the party itself.
                self.window.set_can_link(!there && !groups.is_empty() && groups.iter().flat_map(|g| &g.1).all(|c| c.releases[0].id.is_none()));
                self.in_party.set(groups, self.columns());
                self.find_titles(unsure)
            }
        }
    }

    fn finish_move(&self, from: Place, to: Result<Place, String>) {
        self.window.set_moving(false);
        match to.and_then(|to| self.store.reopen(&to.db()).map(|_| to).map_err(|e| e.to_string())) {
            Ok(to) => {
                let _ = self.reader.send(Tell::Moved { db: to.db(), index: to.index() });
                let _ = self.search.send(Search::Moved(to.index()));
                *self.place.borrow_mut() = to;
                place::clear(&from);
                self.window.set_settings_message("Moved".into())
            }
            Err(e) => self.window.set_settings_message(e.into()),
        }
        self.settle();
        self.find_titles_again();
        self.show_setups()
    }

    /// Lets the library be read, unless Assembly64 is changing it or everything is being moved.
    fn settle(&self) {
        if self.window.get_moving() { return }
        self.shared.settled.store(!self.window.get_updating(), Ordering::SeqCst);
        let _ = self.reader.send(Tell::Look);
    }

    // Searching

    fn kind(n: i32) -> Option<Kind> { Kind::ALL.get(usize::try_from(n - 1).ok()?).copied() }
    fn ask_for(&self, q: Query) { let _ = self.search.send(Search::For(q)); }

    /// Searches the library, or goes back to what was open before if there is nothing to search for.
    fn look_for(&self, text: &str) {
        self.forget_page();
        let w = &self.window;
        if plain(text).is_empty() {
            *self.looking.borrow_mut() = None;
            let Some((step, mut back)) = self.before.take() else { return };
            if matches!(w.get_page(), Page::Found | Page::Group | Page::Versions) {
                *self.back.borrow_mut() = back;
                self.return_to(step)
            } else {
                // Something else is open in front, such as Settings or a competition that was found.
                back.push(step);
                let here = self.here();
                while back.last().is_some_and(|b| b.page == here.page && b.what == here.what && b.game.as_ref().map(Rc::as_ptr) == here.game.as_ref().map(Rc::as_ptr)) { back.pop(); }
                *self.back.borrow_mut() = back;
                w.set_can_go_back(!self.back.borrow().is_empty())
            }
            return
        }
        self.typed.set(Some(Instant::now()));
        self.fresh.set(true);
        self.all_matches.set(false);
        let back = self.back.take();
        if self.before.borrow().is_none() { *self.before.borrow_mut() = Some((self.here(), back)) }
        let q = Query::Text { text: text.into(), kind: Self::kind(w.get_found_kind()) };
        *self.looking.borrow_mut() = Some(q.clone());
        w.set_page(Page::Found);
        self.ask_for(q)
    }
    fn open_group(&self, name: &str) {
        if self.window.get_page() == Page::Group {
            if matches!(&*self.group.borrow(), Some(Query::Group { name: n, .. }) if n == name) { return }
            // The page stays, but what it lists doesn't.
            self.back.borrow_mut().push(self.here())
        }
        self.show_group_page(name);
        self.look_at_group(name)
    }
    fn show_group_page(&self, name: &str) {
        self.window.set_group_kind(0);
        self.window.set_group_only_games(false);
        self.window.set_group_heading(name.into());
        self.window.set_group_summary("".into());
        self.go(Page::Group);
        let id = self.next_list.replace(self.next_list.get() + 1);
        self.show_list(Rc::new(Listing { id, fresh: Cell::default(), lines: Lines::new(Page::Group, &self.me) }))
    }
    /// Lists that can't be gone back to are let go.
    fn show_list(&self, list: Rc<Listing>) {
        let mut kept: Vec<i32> = self.back.borrow().iter().chain(self.before.borrow().iter().flat_map(|(s, b)| b.iter().chain([s]))).filter_map(|s| Some(s.list.as_ref()?.list.id)).collect();
        kept.push(list.id);
        for at in (0..self.group_lists.row_count()).rev() { if self.group_lists.row_data(at).is_some_and(|l| !kept.contains(&l.id)) { self.group_lists.remove(at); } }
        if !self.group_lists.iter().any(|l| l.id == list.id) { self.group_lists.push(GroupList { id: list.id, lines: list.lines.clone().into(), stamp: 0 }) }
        self.window.set_group_list(list.id);
        *self.in_group.borrow_mut() = list
    }
    fn fill_list(&self, lines: Vec<Shown>) {
        let list = self.in_group.borrow().clone();
        list.lines.set(lines);
        if !list.fresh.take() { return }
        let at = self.group_lists.iter().position(|l| l.id == list.id);
        if let Some((at, l)) = at.and_then(|at| Some((at, self.group_lists.row_data(at)?))) { self.group_lists.set_row_data(at, GroupList { stamp: l.stamp + 1, ..l }) }
    }
    fn look_at_group(&self, name: &str) {
        let q = Query::Group { name: name.into(), kind: Self::kind(self.window.get_group_kind()) };
        *self.group.borrow_mut() = Some(q.clone());
        self.in_group.borrow().fresh.set(true);
        self.ask_for(q)
    }

    pub(crate) fn report(&self, r: Report) {
        let w = &self.window;
        match r {
            Report::Reading(now) => { self.reading.set(now); self.draw_year(); self.draw_old(); self.search_again() }
            Report::Intros { finding } => { self.finding.set(finding); self.ask_for(Query::Intros) }
            Report::GameBase { reading, changed, note } => self.gamebase_read(reading, changed, note),
            Report::Games(all) => self.games_matched(all),
            Report::Page { of, page, choices, sure } => self.page_found(of, page, choices, sure),
            Report::Dating(on) => { self.dating.set(on); self.draw_old() }
            Report::Changed(moved) => {
                self.adopt(moved);
                self.look_at_games_again();
                self.show_shelf_again();
                self.ask_for(Query::Year(self.year.get()));
                self.ask_for(Query::OldYears);
                self.ask_for(Query::Intros);
                self.find_titles_again();
                self.find_charts_again();
                self.search_again()
            }
            Report::Found(q, f) => match &q {
                Query::Text { .. } if *self.looking.borrow() == Some(q.clone()) => {
                    // What was only typed past needn't be looked up.
                    for r in self.wanted.take() { self.asked.borrow_mut().remove(&(r.key.clone(), r.id)); }
                    self.show_found(f);
                    // Stay in place if only the library changed.
                    if self.fresh.take() { w.set_found_stamp(w.get_found_stamp() + 1) }
                }
                Query::Maker(_) if *self.group.borrow() == Some(q.clone()) => {
                    self.remember(f.made.iter().map(|m| &m.item.release));
                    w.set_group_summary(plural(f.made.len(), "game").into());
                    self.fill_list(f.made.into_iter().map(Shown::Made).collect())
                }
                Query::Group { .. } | Query::From { .. } if *self.group.borrow() == Some(q.clone()) => {
                    self.remember(f.items.iter().map(|i| &i.release));
                    w.set_group_summary(if f.items.len() < f.all_items { format!("The first {} of {}", f.items.len(), plural(f.all_items, "release")) } else { plural(f.all_items, "release") }.into());
                    let more = f.all_items > f.items.len();
                    let mut apart = f.apart.into_iter().peekable();
                    let mut lines: Vec<Shown> = f.items.into_iter().enumerate().map(|(n, i)| apart.next_if(|a| a.0 == n).map_or(Shown::Item(i), |a| Shown::Made(a.1))).collect();
                    if more { lines.push(Shown::More(format!("Show all {}", plural(f.all_items, "release")))) }
                    self.fill_list(lines)
                }
                Query::Year(y) if *y == self.year.get() => {
                    if f.competitions.is_empty() && !f.years.is_empty() { self.year.set(0); return self.ask_for(Query::Year(0)) }
                    if self.has_competitions.replace(!f.years.is_empty()) == f.years.is_empty() { self.show_shelf_again() }
                    let now = f.competitions.first().map_or(0, |c| c.year);
                    w.set_year(now);
                    let years: Vec<SharedString> = f.years.iter().map(|y| y.to_string().into()).collect();
                    if !w.get_years().iter().eq(years.iter().cloned()) { w.set_years(list(years)) }
                    // A menu goes to its first line when its list changes, so choose the year after that.
                    let me = self.me.clone();
                    Timer::single_shot(Duration::ZERO, move || if let Some(v) = me.upgrade() { v.window.set_year_text(v.window.get_year().to_string().into()) });
                    // Newest first, so the next older year comes after this one.
                    w.set_older(f.years.iter().copied().find(|y| *y < now).unwrap_or(0));
                    w.set_newer(f.years.iter().copied().rfind(|y| *y > now).unwrap_or(0));
                    *self.of_year.borrow_mut() = f.competitions;
                    self.draw_year()
                }
                Query::Series { year, name } if matches!(&*self.what.borrow(), Some(What::Party { year: y, name: n, .. }) if (y, n) == (year, name)) => {
                    w.set_other_years(list(f.competitions.into_iter().map(|c| YearLink { text: c.year.to_string().into(), name: c.name.as_str().into(), id: id_of(&What::Party { year: c.year, name: c.name, version: None }) }).collect()))
                }
                Query::Intros => {
                    let had = self.intros.replace(f.all_items);
                    self.draw_show();
                    if (had == 0) != (f.all_items == 0) { self.show_shelf_again() }
                }
                Query::OldYears => {
                    let years: Vec<SharedString> = f.years.iter().map(|y| y.to_string().into()).collect();
                    if !w.get_old_years().iter().eq(years.iter().cloned()) {
                        let text = w.get_old_year_text();
                        let start = if years.contains(&text) { text } else { years.iter().find(|y| *y == "1988").or(years.last()).cloned().unwrap_or_default() };
                        w.set_old_years(list(years));
                        // A menu goes to its first line when its list changes, so choose the year after that.
                        let me = self.me.clone();
                        Timer::single_shot(Duration::ZERO, move || if let Some(v) = me.upgrade() { v.window.set_old_year_text(start.clone()) });
                    }
                    let had = self.old_years.replace(f.years);
                    self.draw_old();
                    if had.is_empty() != self.old_years.borrow().is_empty() { self.show_shelf_again() }
                }
                Query::Versions(_) | Query::Title(_) if self.family.borrow().as_ref() == Some(&q) => {
                    *self.family.borrow_mut() = None;
                    let Some(first) = f.items.first() else { return };
                    w.set_versions_heading(format!("Versions of {}", first.release.name).into());
                    self.remember(f.items.iter().map(|i| &i.release));
                    self.versions.set(vec![(String::new(), f.items.into_iter().map(|i| Card { releases: vec![i.release], ..Default::default() }).collect())], self.columns());
                    self.go(Page::Versions)
                }
                _ => {}
            },
        }
    }
    fn search_again(&self) {
        if let Some(q) = self.looking.borrow().clone() { self.ask_for(q) }
        if self.window.get_page() == Page::Group { if let Some(q) = self.group.borrow().clone() { self.ask_for(q) } }
    }

    /// Follows releases that go by another key now. What is on screen or running still has the old one.
    fn adopt(&self, moved: Vec<(String, String)>) {
        *self.starred.borrow_mut() = self.store.all::<Release>(shelf::RELEASES).into_iter().map(|l| l.0).collect();
        for (old, new) in moved {
            let on = self.starred.borrow().contains(&new);
            if on { self.starred.borrow_mut().insert(old.clone()); }
            let mut known = self.known.borrow_mut();
            if let Some(r) = known.get_mut(&old) { r.key = new.clone(); let r = r.clone(); known.entry(new.clone()).or_insert(r); }
            if let Some(r) = self.running.borrow_mut().as_mut().filter(|r| r.release.key == old) { r.release.key = new.clone() }
            if let Some(c) = self.waiting.borrow_mut().as_mut().filter(|c| c.release.key == old) { c.release.key = new.clone() }
            if let Some(r) = self.ordering.borrow_mut().as_mut().filter(|r| r.key == old) { r.key = new }
        }
    }

    // Old disks

    fn open_old(&self) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_selected("".into());
        self.window.set_page(Page::Old);
        self.draw_old();
        self.ask_for(Query::OldYears)
    }
    fn draw_old(&self) {
        let mut says: Vec<String> = self.still_reading().into_iter().collect();
        let music = self.library.borrow().as_ref().is_some_and(|l| ["HVSC-games", "HVSC-musicians"].iter().any(|c| l.folders.contains_key(*c)));
        if !music && !self.uses_gamebase() { says.push("Install the HVSC collections in Assembly64 to find out which year games are from.".into()) }
        if self.dating.get() { says.push("Finding out which year your games are from. Until that has finished, some will say their year isn't known.".into()) }
        self.window.set_old_summary(says.join(" ").into());
        self.in_old.set(shelf::old_disks(&self.store).into_iter().map(|(y, d)| Shown::Old(y, d)).collect())
    }
    fn make_old(&self, year: i32) {
        if !self.connected() { return self.say("Connect the drive with your Assembly64 library to make a disk.") }
        if self.window.get_busy() { return }
        self.window.set_busy(true);
        let _ = self.ask.send(Ask::Old { year, index: self.place.borrow().index() });
    }
    /// A disk from any year, but one that has none yet if possible.
    fn surprise(&self) {
        let made: Vec<i32> = shelf::old_disks(&self.store).into_iter().map(|d| d.0).collect();
        let all = self.old_years.borrow().clone();
        let new: Vec<i32> = all.iter().copied().filter(|y| !made.contains(y)).collect();
        let from = if new.is_empty() { all } else { new };
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        if !from.is_empty() { let n = Rng(now).below(from.len()); self.make_old(from[n]) }
    }
    fn fill_old(&self, year: i32) {
        let d = self.store.get::<OldDisk>(shelf::OLD, &year.to_string()).unwrap_or_default();
        self.show_old(year, d.disc, &d.releases)
    }
    fn show_old(&self, year: i32, disc: Disc, releases: &[Release]) {
        self.remember(releases.iter());
        *self.picks.borrow_mut() = disc.picks.iter().filter_map(|p| Some(Card { releases: vec![releases.iter().find(|r| r.key == p.key)?.clone()], reason: p.reason.clone(), others: p.versions, game: p.game, files: p.files.clone(), ..Default::default() })).collect();
        self.window.set_old_year(year);
        self.draw_picks()
    }
    fn look_at_year(&self, year: i32, most: usize) {
        let q = Query::From { year, kind: Self::kind(self.window.get_group_kind()), most };
        *self.group.borrow_mut() = Some(q.clone());
        // A longer list stays where it is.
        if most == MOST { self.in_group.borrow().fresh.set(true) }
        self.ask_for(q)
    }
    fn show_all_of_year(&self) {
        let Some(Query::From { year, .. }) = *self.group.borrow() else { return };
        self.look_at_year(year, usize::MAX)
    }

    // Competitions

    /// The newest disk there is.
    fn newest(&self) -> Option<What> { shelf::latest(&self.store).map(|l| What::Mixed(l.0)) }
    /// CSDb's number for a competition.
    fn on_csdb(&self, year: i32, name: &str) -> Option<u32> { self.store.get("party", &competition(year, name)) }

    fn open_competitions(&self) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_selected("".into());
        self.window.set_page(Page::Competitions);
        self.ask_for(Query::Year(self.year.get()))
    }
    fn draw_year(&self) {
        let all = self.of_year.borrow().clone();
        let mut says = vec![plural(all.len(), "competition")];
        says.extend(self.still_reading());
        self.window.set_year_summary(says.join(". ").into());
        let (big, small): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| c.entries >= SMALL);
        // With nothing big, there is nothing to hide them behind.
        let fold = !big.is_empty() && !small.is_empty();
        let more = format!("{} with fewer than five entries", small.len());
        let mut lines: Vec<Shown> = big.into_iter().map(Shown::Party).collect();
        if fold { lines.push(Shown::More(if self.unfolded.get() { "Hide the small ones".into() } else { more })) }
        if !fold || self.unfolded.get() { lines.extend(small.into_iter().map(Shown::Party)) }
        self.in_years.set(lines)
    }
    /// The keeper may be waiting for CSDb, and a competition's folders needn't.
    fn open_party_now(&self, year: i32, name: &str, version: Option<String>) {
        let (db, library, name, asker) = (self.place.borrow().db(), self.library.borrow().clone(), name.to_string(), self.number_opened);
        if self.window.get_moving() { return }
        std::thread::spawn(move || {
            let Ok(s) = Store::open(&db) else { return };
            let news = Party::new(&s, year, &name, version).entries(library.as_ref(), None);
            // Unless the keeper was first.
            tell(asker, move |v| if v.opening.get() { v.news(news) })
        });
    }
    /// Opens a competition in front of this page.
    fn step_to(&self, what: What) {
        let (here, what) = (self.here(), shelf::with_news(&self.store, what));
        if matches!(here.page, Page::Tiles | Page::Mixed) && here.what.as_ref() == Some(&what) { return }
        self.back.borrow_mut().push(here);
        self.open_disc(what);
        self.window.set_can_go_back(true)
    }
    fn star_party(&self, year: i32, name: &str) {
        let _ = shelf::star_party(&self.store, year, name);
        if let Some(w) = self.what.borrow().as_ref() { self.window.set_disc_starred(shelf::starred(&self.store, w)) }
        for l in [&self.in_found, &self.in_years] { l.refresh(|s| matches!(s, Shown::Party(_))) }
        self.show_shelf_again()
    }

    fn link_state(&self, busy: bool, message: &str) {
        if !busy && message.is_empty() { self.window.set_linking(false) }
        self.window.set_link_busy(busy);
        self.window.set_link_message(message.into())
    }
    /// The person says which competition on CSDb this is.
    fn add_link(&self, text: &str) {
        let Some(What::Party { year, name, version }) = self.what.borrow().clone() else { return };
        let Some(link) = linked(text) else { return self.link_state(false, "Paste the address of the party's page on csdb.dk, or the number in it.") };
        if contact(&self.store).is_none() { return self.link_state(false, "CSDb needs your e-mail address first. Add it in Settings.") }
        self.link_state(true, "Asking CSDb…");
        let _ = self.ask.send(Ask::Link { year, name, version, link });
    }

    /// Looks for the titles of entries that are only named after their group. Ends any earlier search.
    fn find_titles(&self, entries: Vec<Release>) {
        self.job.set(self.job.get() + 1);
        *self.unsure.borrow_mut() = entries.clone();
        let Some(library) = self.library.borrow().clone() else { return };
        let id = match &*self.what.borrow() { Some(What::Party { year, name, .. }) => self.on_csdb(*year, name), _ => None };
        let event = id.and_then(|i| known_event(&self.store, i));
        let _ = self.titles.send(Job { number: self.job.get(), index: self.place.borrow().index(), library, entries, event });
    }
    /// The library may have more to say now.
    fn find_titles_again(&self) {
        let entries = self.unsure.borrow().clone();
        if !entries.is_empty() { self.find_titles(entries) }
    }
    fn title(&self, job: u64, found: Vec<Titled>) {
        if job != self.job.get() || self.window.get_moving() { return }
        let mut names: HashMap<String, String> = HashMap::new();
        {
            let mut groups = self.in_party.groups.borrow_mut();
            for c in groups.iter_mut().flat_map(|g| &mut g.1) {
                let Some(t) = found.iter().find(|t| t.place == place_of(&c.releases[0])) else { continue };
                names.insert(t.release.key.clone(), std::mem::replace(&mut c.releases[0], t.release.clone()).name);
            }
        }
        // It may have been known by its folder, or by a number that CSDb's results suggested.
        let now: Vec<_> = found.iter().flat_map(|t| [&t.place, &t.was].map(|old| (old.clone(), &t.release, names.get(&t.release.key).cloned()))).collect();
        self.now_known_as(now);
        // A favourite gets its number too, or it would never have a picture.
        for r in found.iter().map(|t| &t.release).filter(|r| r.id.is_some()) {
            if self.store.get::<Release>(shelf::RELEASES, &r.key).is_some_and(|s| s.id.is_none()) { let _ = self.store.put(shelf::RELEASES, &r.key, r); }
        }
        self.remember(found.iter().map(|t| &t.release));
        let keys: HashSet<String> = found.iter().map(|t| t.release.key.clone()).collect();
        self.titled.borrow_mut().extend(found.into_iter().map(|t| (t.place, t.release)));
        self.in_party.refresh(|r| keys.contains(&r.key))
    }

    /// Entries that had another key until now, with the name they had. Stars, saves and choices go with them.
    fn now_known_as(&self, all: Vec<(String, &Release, Option<String>)>) {
        let now: HashMap<&str, &Release> = all.iter().filter(|(old, r, _)| *old != r.key).map(|(old, r, _)| (old.as_str(), *r)).collect();
        if now.is_empty() { return }
        let kept = shelf::follow(&self.store, &|old| now.get(old).map(|r| r.key.clone())).unwrap_or_default();
        for (_, r, name) in all.iter().filter(|(_, r, _)| kept.iter().any(|k| k.1 == r.key)) {
            // It may have been starred when it only had its group's name.
            if self.store.get::<Release>(shelf::RELEASES, &r.key).is_some_and(|s| Some(&s.name) == name.as_ref() || s.name == r.group) { let _ = self.store.put(shelf::RELEASES, &r.key, r); }
        }
        self.adopt(now.into_iter().map(|(old, r)| (old.to_string(), r.key.clone())).collect());
        if !kept.is_empty() { self.show_shelf_again() }
    }

    fn still_reading(&self) -> Option<String> {
        if let Some((n, of)) = self.reading.get() { return Some(format!("Still reading your library ({n} of {of} collections read), so there may be more.")) }
        self.window.get_updating().then(|| "Assembly64 is updating, so the newest things may be missing.".into())
    }

    fn show_found(&self, mut f: Found) {
        // It may have been removed while the library's drive was away.
        if !self.uses_gamebase() { f.made.clear() }
        self.remember(f.items.iter().chain(&f.close).chain(f.made.iter().map(|m| &m.item)).map(|i| &i.release));
        let nothing = f.items.is_empty() && f.made.is_empty() && f.groups.is_empty() && f.competitions.is_empty();
        let mut says = vec![];
        if nothing { says.push("Nothing in your library has that name.".to_string()) }
        else if f.all_items > MOST { says.push(format!("The first {MOST} of {} items. Type more to narrow them down.", f.all_items)) }
        if let Some(s) = self.still_reading() { says.push(s) }
        else if !self.connected() { says.push("Your library isn't connected, so nothing can be run.".into()) }
        self.window.set_found_summary(says.join(" ").into());
        let mut lines = vec![];
        let (all, some) = (f.competitions.len(), if self.all_matches.get() { usize::MAX } else { SOME });
        if all > 0 { lines.push(Shown::Heading(format!("Competitions ({all})"))) }
        lines.extend(f.competitions.into_iter().take(some).map(Shown::Party));
        if all > some { lines.push(Shown::More(format!("Show all {all} competitions"))) }
        let mut made = vec![];
        let mut add = |heading: String, groups: Vec<Group>, items: Vec<Item>| {
            if groups.is_empty() && items.is_empty() { return }
            lines.push(Shown::Heading(heading));
            lines.extend(groups.into_iter().map(Shown::Group));
            lines.extend(items.into_iter().map(Shown::Item));
        };
        let some = f.groups.len();
        add(if f.all_groups > some { format!("Groups ({some} of {})", f.all_groups) } else { "Groups".into() }, f.groups, vec![]);
        add(format!("Items ({})", f.all_items), vec![], f.items);
        if !f.made.is_empty() { made.push(Shown::Heading(if f.made.len() < MOST { format!("By maker or publisher ({})", f.made.len()) } else { format!("By maker or publisher (the first {MOST})") })) }
        made.extend(f.made.into_iter().map(Shown::Made));
        add("Close matches".into(), f.close_groups, f.close);
        lines.extend(made);
        self.in_found.set(lines)
    }

    fn browse(&self, kind: &str, id: u32) {
        self.open_page(&page(kind, id))
    }
    fn open_page(&self, address: &str) {
        if open::that_detached(address).is_err() { self.say("Couldn't open your browser.") }
    }

    // Finding things

    fn connected(&self) -> bool { self.library.borrow().as_ref().is_some_and(|l| l.connected()) }
    fn columns(&self) -> usize { self.window.get_cols().max(1) as usize }
    fn remember<'a>(&self, r: impl Iterator<Item = &'a Release>) { self.known.borrow_mut().extend(r.map(|r| (r.key.clone(), r.clone()))) }
    /// Its number on CSDb, from an update's list or from Assembly64's server.
    fn number(&self, r: &Release) -> Option<u32> { r.id.or_else(|| self.numbers.borrow().get(&r.key).copied()) }
    fn detail(&self, r: &Release) -> Option<Details> { self.details.borrow().get(&self.number(r)?).cloned() }

    fn tile(&self, c: &Card, page: Page) -> Tile {
        let mut t = self.tile_for(c, page, None, c.game);
        if c.game.is_some() { t.key = game::known_as("", c.game).into() }
        t
    }
    /// `every` is the key of a row that stands for all versions of a game, and `known` is which of GameBase's it is.
    fn tile_for(&self, c: &Card, page: Page, every: Option<&str>, known: Option<u32>) -> Tile {
        let Some(r) = c.releases.first() else { return Tile::default() };
        let d = self.detail(r).unwrap_or_default();
        let many = c.releases.len() > 1;
        let empty = |r: &Release| self.store.get::<bool>(crate::fresh::empty(r), &r.key).unwrap_or(false);
        let name = d.image_url.clone().or_else(|| self.store.get("picture", &self.number(r)?.to_string())).and_then(|u| screenshot_name(&u));
        let image = name.and_then(|n| self.picture(&n));
        let format = self.store.get::<String>("format", &r.key);
        // Pages stay alive behind the one on show, but only that one may ask. An empty folder may have been filled since.
        if self.window.get_page() == page && (image.is_none() || format.is_none() || self.store.get::<bool>(crate::fresh::empty(r), &r.key) != Some(false)) { self.want(r) }
        let key = if many { format!("{VERSIONS}{}", r.key) } else { r.key.clone() };
        // On a game's own page there is nothing more to say about its versions.
        let game = if page == Page::Game { None } else { self.match_of(every.unwrap_or(&key), r, many || every.is_some(), known, self.window.get_page() == page) };
        let image = image.or_else(|| self.far_picture(game.as_ref()?));
        let note = match (self.number(r), self.detail(r)) {
            _ if self.window.get_email().is_empty() => "",
            (Some(_), Some(d)) if d.image_url.is_none() => "No screenshot",
            (Some(_), _) => "Loading…",
            (None, _) => "",
        };
        // Data for a memory expansion is no use without the program that reads it.
        let lacks = if self.store.get::<bool>("only data", &r.key) == Some(true) { "Program missing" } else { "No files in Assembly64" };
        let year = if r.year > 0 { r.year.to_string() } else { String::new() };
        let (date, ai) = self.fresh_facts.borrow().get(&r.key).cloned().unwrap_or_default();
        let date = d.date.or(Some(date).filter(|d| !d.is_empty()));
        let date = date.map(|d| shelf::pretty(&d)).unwrap_or(year);
        let date = match c.score { Some(s) if date.is_empty() => format!("{s:.1}"), Some(s) => format!("{s:.1} · {}", date.rsplit(' ').next().unwrap_or_default()), None => date };
        Tile {
            key: key.into(),
            name: r.name.as_str().into(), kind: r.kind.one().into(), group: r.group.as_str().into(),
            date: date.into(), reason: c.reason.as_str().into(),
            others: c.others as i32, page: game.is_some(), place: c.place as i32, is_new: c.new, ai: d.ai || ai, empty: c.releases.iter().all(empty), lacks: lacks.into(), format: format.unwrap_or_default().into(), versions: c.releases.len() as i32, note: note.into(), on_csdb: self.number(r).is_some(),
            starred: self.starred.borrow().contains(&r.key), liked: self.liked.borrow().contains(&r.group),
            has_image: image.is_some(), image: image.unwrap_or_default(),
        }
    }

    /// Asks the worker about a release on screen, but not over and over.
    fn want(&self, r: &Release) {
        let mut asked = self.asked.borrow_mut();
        if asked.get(&(r.key.clone(), r.id)).is_some_and(|t| t.elapsed() < ASK_AGAIN) { return }
        asked.insert((r.key.clone(), r.id), Instant::now());
        self.wanted.borrow_mut().push(r.clone())
    }

    fn picture(&self, name: &str) -> Option<Image> {
        let now = self.now();
        let mut held = self.pictures.borrow_mut();
        if let Some(p) = held.get_mut(name) { p.1 = now; return Some(p.0.clone()) }
        let i = image::load_from_memory(&fs::read(self.place.borrow().pictures().join(name)).ok()?).ok()?.to_rgba8();
        drop(held);
        let i = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(i.as_raw(), i.width(), i.height()));
        self.hold(name, i.clone(), now);
        Some(i)
    }
    /// For telling how long ago a picture was drawn.
    fn now(&self) -> u64 { self.opened.elapsed().as_millis() as u64 }
    /// Keeps a picture in memory, in place of the one not seen for longest.
    fn hold(&self, name: &str, i: Image, now: u64) {
        let mut held = self.pictures.borrow_mut();
        // One drawn just now may still be on screen, and would only have to be read again.
        while held.len() >= PICTURES && !held.contains_key(name) {
            let Some(old) = held.iter().filter(|p| p.1 .1 + 2000 < now).min_by_key(|p| p.1 .1).map(|p| p.0.clone()) else { break };
            held.remove(&old);
        }
        held.insert(name.into(), (i, now));
    }

    // Pages

    fn here(&self) -> Step { Step { page: self.window.get_page(), heading: self.window.get_heading(), what: self.what.borrow().clone(), list: self.group.borrow().clone().filter(|_| self.window.get_page() == Page::Group).map(|q| Listed { q, heading: self.window.get_group_heading(), summary: self.window.get_group_summary(), list: self.in_group.borrow().clone() }), game: self.game_here() } }
    fn go(&self, page: Page) {
        self.forget_page();
        let here = self.here();
        if here.page == page { return }
        self.back.borrow_mut().push(here);
        self.window.set_page(page)
    }
    fn go_back(&self) {
        let Some(step) = self.back.borrow_mut().pop() else { return };
        self.return_to(step)
    }
    fn return_to(&self, step: Step) {
        self.forget_page();
        // GameBase has been removed, and its pages with it.
        if step.game.is_some() && !self.uses_gamebase() {
            if !self.back.borrow().is_empty() { return self.go_back() }
            if let Some(n) = self.newest() { return self.show(n) }
        }
        let w = &self.window;
        w.set_can_go_back(!self.back.borrow().is_empty());
        if step.what != *self.what.borrow() {
            match step.what {
                Some(what) => self.open_disc(what),
                // The first disk may have been made since.
                None => match self.newest().filter(|_| step.page == Page::Empty) { Some(n) => return self.show(n), None => *self.what.borrow_mut() = None },
            }
        }
        w.set_heading(step.heading);
        if let Some(Listed { q, heading, summary, list }) = step.list.filter(|l| l.list.id != self.in_group.borrow().id) {
            let kind = match &q { Query::Group { kind, .. } | Query::From { kind, .. } => *kind, _ => None };
            w.set_group_kind(kind.and_then(|k| Kind::ALL.iter().position(|a| *a == k)).map_or(0, |i| i as i32 + 1));
            w.set_group_heading(heading);
            w.set_group_only_games(matches!(q, Query::Maker(_)));
            w.set_group_summary(summary);
            self.show_list(list);
            *self.group.borrow_mut() = Some(q.clone());
            // The library may have changed since.
            self.ask_for(q)
        }
        if let Some(g) = step.game { self.show_game(g) }
        w.set_page(step.page);
        if matches!(step.page, Page::Competitions | Page::Old | Page::Show | Page::Fresh | Page::Charts) { w.set_selected("".into()) }
        self.redraw(|_| true)
    }
    /// Whether the page was opened from a list, so Back has to go on working. News can wait until they leave it.
    fn reading_a_list(&self) -> bool { self.before.borrow().is_none() && matches!(self.window.get_page(), Page::Group | Page::Game | Page::Versions) }
    fn say_empty(&self, heading: &str, summary: &str) {
        if self.reading_a_list() { return }
        self.window.set_heading(heading.into());
        self.window.set_summary(summary.into());
        let empty = Step { page: Page::Empty, heading: heading.into(), what: None, list: None, game: None };
        if let Some(b) = self.before.borrow_mut().as_mut() { *b = (empty, vec![]) }
        else if !matches!(self.window.get_page(), Page::Settings | Page::Competitions | Page::Old | Page::Show | Page::Fresh | Page::Charts) { self.window.set_page(Page::Empty) }
        else { *self.back.borrow_mut() = vec![empty] }
    }

    fn show_shelf(&self, search: &str) {
        let boxes = shelf::boxes(&self.store, search);
        let newly = shelf::fresh(&self.store);
        if self.newly.replace(newly.clone()) != newly { for l in [&self.in_found, &self.in_years] { l.refresh(|s| matches!(s, Shown::Party(_))) } }
        let day = shelf::latest(&self.store).map(|l| shelf::pretty(&l.1)).unwrap_or_default();
        // The year goes without saying.
        let day = day.rsplit_once(' ').map(|d| d.0).unwrap_or_default();
        if !search.is_empty() { if let Some(b) = boxes.first() { self.window.set_open_box(b.name.as_str().into()) } }
        let mut boxes: Vec<DiskBox> = boxes.into_iter().map(|b| DiskBox {
            date: if b.name == shelf::NEW { day.into() } else { Default::default() }, name: b.name.into(), opens: 0,
            disks: list(b.disks.into_iter().map(|d| Disk { id: id_of(&d.what), title: d.title.into(), subtitle: d.subtitle.into(), look: match d.what { What::Mixed(_) => 0, What::Party { .. } => 1, _ => 2 } }).collect()),
        }).collect();
        let mut page = |name: &str, opens| boxes.push(DiskBox { name: name.into(), opens, ..Default::default() });
        if !self.old_years.borrow().is_empty() || self.in_old.row_count() > 0 { page("Disks", 2) }
        page("Just released", 4);
        page("Charts", 5);
        if self.has_competitions.get() { page("Competitions", 1) }
        if self.intros.get() > 0 { page("Intro show", 3) }
        self.window.set_boxes(list(boxes))
    }
    fn show_shelf_again(&self) { let t = self.window.get_shelf_search(); self.show_shelf(&t) }

    /// Opens a disc from the shelf.
    fn show(&self, what: What) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_can_go_back(false);
        self.open_disc(what)
    }
    fn open_disc(&self, what: What) {
        self.forget_page();
        let w = &self.window;
        let what = shelf::with_news(&self.store, what);
        *self.what.borrow_mut() = Some(what.clone());
        self.titled.borrow_mut().clear();
        self.find_titles(vec![]);
        w.set_other_years(ModelRc::default());
        w.set_can_link(false);
        self.link_state(false, "");
        w.set_selected(id_of(&what));
        w.set_disc_starred(shelf::starred(&self.store, &what));
        let boxes = shelf::boxes(&self.store, "");
        let open = w.get_open_box();
        let holding: Vec<_> = boxes.iter().filter(|b| b.disks.iter().any(|d| d.what == what)).map(|b| b.name.as_str()).collect();
        if !holding.contains(&open.as_str()) { if let Some(b) = holding.first() { w.set_open_box((*b).into()) } }
        match &what {
            What::Mixed(version) => {
                let seen = self.seen(version);
                self.show_mixed(version, &shelf::pretty(&seen), self.store.get("disc", version).unwrap_or_default(), false)
            }
            What::Kept(key) => {
                let Some(k) = self.store.get::<shelf::Kept>(shelf::DISCS, key) else { return };
                match &k.what {
                    What::Mixed(version) => self.show_mixed(version, &k.title, k.disc, true),
                    What::Old(year) => {
                        w.set_heading(format!("Disk from {year}").into());
                        w.set_kept(true);
                        w.set_page(Page::Mixed);
                        self.show_old(*year, k.disc, &k.releases)
                    }
                    _ => {}
                }
            }
            What::Party { year, name, version } => {
                self.in_party.set(vec![], self.columns());
                w.set_heading(name.as_str().into());
                w.set_summary("Finding every entry in your library…".into());
                w.set_can_star(true);
                w.set_party_on_csdb(self.on_csdb(*year, name).is_some());
                w.set_tile_stamp(w.get_tile_stamp() + 1);
                w.set_page(Page::Tiles);
                let _ = self.ask.send(Ask::Party { year: *year, name: name.clone(), version: version.clone() });
                self.opening.set(true);
                self.open_party_now(*year, name, version.clone());
                self.ask_for(Query::Series { year: *year, name: name.clone() });
            }
            What::Favourites => {
                let all: Vec<Release> = self.store.all::<Release>(shelf::RELEASES).into_iter().map(|r| r.1).collect();
                self.remember(all.iter());
                w.set_heading("My favourites".into());
                w.set_summary(plural(all.len(), "release").into());
                w.set_can_star(false);
                w.set_party_on_csdb(false);
                let mut groups: Vec<(String, Vec<Card>)> = vec![];
                for k in Kind::ALL {
                    let cards: Vec<Card> = all.iter().filter(|r| r.kind == k).map(|r| Card { releases: vec![r.clone()], ..Default::default() }).collect();
                    if !cards.is_empty() { groups.push((k.label().into(), cards)) }
                }
                self.in_party.set(groups, self.columns());
                w.set_tile_stamp(w.get_tile_stamp() + 1);
                w.set_page(Page::Tiles);
            }
            What::Old(year) => {
                w.set_heading(format!("Disk from {year}").into());
                w.set_kept(false);
                w.set_page(Page::Mixed);
                self.fill_old(*year)
            }
        }
    }
    fn seen(&self, version: &str) -> String { self.store.versions().into_iter().find(|v| v.0 == version).map(|v| v.1).unwrap_or_default() }

    fn show_mixed(&self, version: &str, title: &str, disc: Disc, kept: bool) {
        self.window.set_heading(format!("Disk of {title}").into());
        self.window.set_kept(kept);
        self.window.set_page(Page::Mixed);
        self.fill_mixed(version, disc)
    }
    fn fill_mixed(&self, version: &str, disc: Disc) {
        let all = self.store.releases(version);
        self.remember(all.iter());
        self.remember(disc.extra.iter());
        let picks = disc.picks.iter().filter_map(|p| Some(Card { releases: vec![all.iter().chain(&disc.extra).find(|r| r.key == p.key)?.clone()], reason: p.reason.clone(), ..Default::default() })).collect();
        *self.picks.borrow_mut() = picks;
        self.window.set_old_year(0);
        self.draw_picks();
        self.window.set_note_text(note_text(&all).into());
        self.draw_note()
    }
    fn draw_picks(&self) { self.window.set_picks(list(self.picks.borrow().iter().map(|c| self.tile(c, Page::Mixed)).collect())) }
    fn draw_note(&self) {
        // VICE comes with a copy of the C64's letters. Each system keeps it somewhere else.
        let bin = self.vice.borrow().clone().unwrap_or_default();
        let places = ["../VICE.app/Contents/Resources/share/vice/C64", "../share/vice/C64", "../lib/vice/C64", "C64"];
        let letters = places.iter().find_map(|p| fs::read(bin.join(p).join("chargen-901225-01.bin")).ok()).unwrap_or_default();
        let Some((w, h, dots)) = note::draw(&self.window.get_note_text(), &letters) else { return self.window.set_note(Image::default()) };
        let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
        for (p, lit) in b.make_mut_slice().iter_mut().zip(dots) { *p = if lit { Rgba8Pixel::new(0x94, 0x8a, 0xe8, 255) } else { Rgba8Pixel::new(0x35, 0x28, 0x79, 255) } }
        self.window.set_note(Image::from_rgba8(b))
    }

    /// The update behind the disc now open.
    fn version(&self) -> Option<String> {
        match self.what.borrow().as_ref()? {
            What::Mixed(v) => Some(v.clone()),
            What::Party { version, .. } => version.clone(),
            What::Kept(k) => match self.store.get::<shelf::Kept>(shelf::DISCS, k)?.what { What::Mixed(v) => Some(v), _ => None },
            What::Favourites | What::Old(_) => None,
        }
    }
    fn open_box(&self) {
        let year = self.window.get_old_year();
        if year > 0 {
            self.show_group_page(&format!("More from {year}"));
            return self.look_at_year(year, MOST)
        }
        let Some(v) = self.version() else { return };
        self.go(Page::Box);
        self.window.set_heading(format!("Everything from {}", shelf::pretty(&self.seen(&v))).into());
        self.fill_box()
    }
    fn fill_box(&self) {
        let Some(v) = self.version() else { return };
        let (all, today, f) = (self.store.releases(&v), today(), self.filter.borrow().clone());
        let total = all.len();
        let mut found: Vec<Release> = all.into_iter().filter(|r| f.matches(r, self.detail(r).as_ref(), &today)).collect();
        // Newest first. Releases with only a year go after dated ones from that year.
        found.sort_by_cached_key(|r| (std::cmp::Reverse(self.detail(r).and_then(|d| d.date).unwrap_or(r.year.to_string())), r.name.to_lowercase()));
        self.window.set_box_summary(format!("{} of {total}", plural(found.len(), "release")).into());
        let cards = group_versions(found).into_iter().map(|releases| Card { releases, ..Default::default() }).collect();
        self.in_box.set(vec![(String::new(), cards)], self.columns());
        self.window.set_box_stamp(self.window.get_box_stamp() + 1)
    }

    /// Redraws every tile for a release that passes the test.
    fn redraw(&self, about: impl Fn(&Release) -> bool) {
        if self.picks.borrow().iter().any(|c| c.releases.iter().any(&about)) { self.draw_picks() }
        for r in [&self.in_box, &self.in_party, &self.versions, &self.in_fresh, &self.in_charts] { r.refresh(&about) }
        for l in [&self.in_found, &self.in_group.borrow().lines, &self.in_watched, &self.in_game] { l.refresh(|s| matches!(s, Shown::Item(i) | Shown::Made(Made { item: i, .. }) | Shown::Version(i, _) if about(&i.release))) }
        self.draw_show()
    }

    // Stars and hearts

    fn star(&self, key: &str) {
        let made = self.made_here(key).map(|m| m.item.release.key);
        let key = made.as_deref().unwrap_or(key);
        let Some(r) = self.known.borrow().get(key).cloned() else { return };
        let Ok(on) = shelf::star_release(&self.store, &r) else { return };
        for k in [key, r.key.as_str()] { if on { self.starred.borrow_mut().insert(k.into()); } else { self.starred.borrow_mut().remove(k); } }
        self.redraw(|r| r.key == key);
        if self.window.get_page() == Page::Game { let mut g = self.window.get_game(); g.starred = self.starred.borrow().contains(g.key.as_str()); self.window.set_game(g) }
        self.show_shelf_again()
    }
    fn star_disc(&self) {
        let Some(what) = self.what.borrow().clone() else { return };
        let _ = match &what {
            What::Mixed(v) => shelf::star_mixed(&self.store, v).map(drop),
            What::Party { year, name, .. } => return self.star_party(*year, name),
            // Taking the star off a kept disc puts it away, so go back to its update.
            What::Kept(key) => {
                let from = self.store.get::<shelf::Kept>(shelf::DISCS, key).map(|k| k.what);
                let _ = self.store.remove(shelf::DISCS, key);
                if let Some(w) = from { self.show(w) }
                Ok(())
            }
            What::Old(year) => { let done = shelf::star_old(&self.store, *year).map(drop); self.draw_old(); done }
            What::Favourites => Ok(()),
        };
        if let Some(w) = self.what.borrow().as_ref() { self.window.set_disc_starred(shelf::starred(&self.store, w)) }
        self.show_shelf_again()
    }
    fn like(&self, group: &str) {
        let on = !self.liked.borrow().contains(group);
        let done = if on { self.store.put("liked", group, &true) } else { self.store.remove("liked", group) };
        if done.is_err() { return }
        if on { self.liked.borrow_mut().insert(group.into()); } else { self.liked.borrow_mut().remove(group); }
        self.redraw(|r| r.group == group);
        self.in_found.refresh(|s| matches!(s, Shown::Group(g) if g.name == group))
    }

    // Running things

    fn click(&self, key: &str) {
        if self.run_made(key) { return }
        if (key.starts_with(FAMILY) || key.starts_with(VERSIONS)) && self.has_page(key) { return self.open_game(key) }
        self.list_versions(key)
    }
    /// Opens a list of versions, or runs what isn't one.
    fn list_versions(&self, key: &str) {
        if key.starts_with(FAMILY) || key.starts_with(VERSIONS) { self.forget_listed() }
        if let Some(f) = key.strip_prefix(FAMILY) {
            let q = Query::Versions(f.into());
            *self.family.borrow_mut() = Some(q.clone());
            return self.ask_for(q)
        }
        let Some(first) = key.strip_prefix(VERSIONS) else { return self.run(key, self.game_file(key)) };
        let cards = self.in_box.groups.borrow().iter().flat_map(|g| &g.1).find(|c| c.releases[0].key == first).cloned();
        let Some(c) = cards else { return };
        self.window.set_versions_heading(format!("Versions of {}", c.releases[0].name).into());
        self.versions.set(vec![(String::new(), c.releases.into_iter().map(|r| Card { releases: vec![r], ..Default::default() }).collect())], self.columns());
        self.go(Page::Versions)
    }

    fn say(&self, text: &str) {
        let w = &self.window;
        // A game that is still running keeps its buttons.
        if !self.running.try_borrow().is_ok_and(|r| r.is_some()) {
            w.set_playing(false); w.set_disks(ModelRc::default()); w.set_files(ModelRc::default()); w.set_can_type_run(false);
        }
        w.set_status(text.into())
    }
    fn stop(&self) {
        self.port.store(0, Ordering::SeqCst);
        self.turn.set(self.turn.get() + 1);
        self.stop_fetching();
        let looking = self.waiting.borrow_mut().take().is_some();
        self.window.set_asking_ultimate(false);
        let on_ultimate = self.window.get_on_ultimate();
        self.window.set_on_ultimate(false);
        let old = self.running.borrow_mut().take().map(|r| r.player);
        let show = self.show.borrow_mut().take();
        // The first intro of a show may still be on its way there.
        let there = match &old { Some(Player::Ultimate(u)) => Some(u.clone()), _ => show.as_ref().and_then(|s| s.on.clone()) };
        // The button still says Stop after one that failed. If this fails too it can be dismissed, because the Ultimate may be switched off.
        let again = there.is_none() && old.is_none() && show.is_none() && !looking && on_ultimate;
        if let Some(u) = there.or_else(|| self.last.borrow().clone().filter(|_| again)) {
            // It may still be busy sending.
            u.give_up();
            self.send_errand(move || u.stop(), move |v, done| if let Err(t) = done {
                // By now something else may be in the bar.
                if v.running.borrow().is_some() || v.waiting.borrow().is_some() || v.awaited.borrow().is_some() { return }
                // It may say why a show ended.
                v.say(format!("{} It may still be running: {t}.", v.window.get_status()).trim());
                v.window.set_on_ultimate(!again)
            })
        }
        // Waits for VICE, so that its disks are complete before they are used again.
        drop(old);
        if show.is_some() { self.draw_show() }
        self.say("");
        if let Err(e) = saves::settle(&self.store, &self.place.borrow()) { self.say(&e.to_string()) }
    }
    fn notice_quit(&self) {
        let (early, taken) = {
            let mut running = self.running.borrow_mut();
            let Some(r) = running.as_mut() else { return };
            let Player::Vice(v) = &mut r.player else { return };
            let taken = v.monitor.taken();
            if !taken && !v.has_quit() { return }
            (r.started.elapsed() < Duration::from_secs(3), taken)
        };
        self.stop();
        if taken { return self.say("Another program was talking to VICE, so it was closed. Try again.") }
        if early { self.say("VICE closed as soon as it started. Try another setup.") }
    }

    /// The release's folder, and its disks in the order the user saved or as worked out.
    fn disks_of(&self, r: &Release, files: &[PathBuf]) -> Vec<PathBuf> {
        let saved: Option<Vec<PathBuf>> = self.store.get("disks", &r.key);
        // Saved without the library's own folder, so moving the library keeps them.
        saved.map(|s| s.iter().filter_map(|n| files.iter().find(|f| f.ends_with(n)).cloned()).collect::<Vec<_>>()).filter(|s| !s.is_empty()).unwrap_or_else(|| sides(files, &r.name))
    }

    fn run(&self, key: &str, file: Option<PathBuf>) { self.run_with(key, file, None) }
    fn run_with(&self, key: &str, file: Option<PathBuf>, image: Option<PathBuf>) {
        let Some(r) = self.known.borrow().get(key).cloned() else { return };
        // It starts as soon as it's here.
        if self.awaits(key) { return }
        self.stop();
        let r = self.best_of(&r);
        if self.must_fetch(&r) { return self.fetch(r, file, image) }
        let library = self.library_of(&r);
        if !library.as_ref().is_some_and(|l| l.connected()) { return self.say("Connect the drive with your Assembly64 library to run this.") }
        // An update may have given its file another number.
        let r = if intros::is_intro(key) {
            let now = library.as_ref().and_then(|l| intros::as_it_was(&self.place.borrow().index(), l, &r));
            let Some(now) = now else { return self.say(&format!("{} isn't in your Assembly64 library any more.", r.name)) };
            now
        } else { r };
        let all = library.as_ref().map(|l| l.files(&r)).unwrap_or_default();
        let disks = self.disks_of(&r, &all);
        let count = disks.len();
        let mut files = disks.clone();
        files.extend(all.iter().filter(|f| !disks.contains(f)).cloned());
        // Since it was chosen, the release may have turned out to be in another folder too.
        let named = |p: &Path| p.file_name().map(|n| n.to_ascii_lowercase());
        let among = |all: &[PathBuf], f: Option<PathBuf>| f.and_then(|f| all.iter().position(|x| *x == f).or_else(|| all.iter().position(|x| named(x) == named(&f)))).unwrap_or(0);
        let index = among(&files, file);
        let Some(first) = files.get(index).cloned() else { return self.say(&format!("Assembly64 has no files for {}.", r.name)) };
        let setup = vice::setup_for(&self.store, &r.key, r.kind, &first);
        let memory = if vice::takes_memory(&first) { library.as_ref().map(|l| l.memory(&r, Some(&first))).unwrap_or_default() } else { vec![] };
        let image = memory.get(among(&memory, image)).cloned();
        let chosen = Chosen { release: r, files, count, index, memory, image, setup, set_aside: false };
        if chosen.setup.ultimate { self.try_ultimate(chosen) } else { self.start_vice(chosen, None) }
    }

    /// VICE and the Ultimate both get copies, starting from anything saved before.
    fn copies(&self, c: &Chosen) -> Result<Copies> {
        let dir = self.library_of(&c.release).and_then(|l| l.find(&c.release)).unwrap_or_default();
        // Every side, so any can be swapped in. A file that isn't a side runs alone.
        let mut wanted = c.files[..c.count].to_vec();
        if c.index >= c.count { wanted.push(c.file().into()) }
        let ready = saves::begin(&self.store, &self.place.borrow(), &c.release, &dir, &wanted)?;
        let mut disks = ready.disks;
        let first = disks.get(c.index.min(c.count)).cloned().unwrap_or_default();
        disks.truncate(c.count);
        Ok(Copies { first, disks, set_aside: ready.set_aside || c.set_aside })
    }

    /// `why` is what kept the Ultimate from running it.
    fn start_vice(&self, c: Chosen, why: Option<Trouble>) {
        let Some(bin) = self.vice.borrow().clone() else {
            return self.say(&match why { Some(t) => format!("{}: {t}. Choose where VICE is in Settings to run it there.", c.release.name), None => "Choose where VICE is in Settings to run this.".into() })
        };
        let copies = match self.copies(&c) { Ok(x) => x, Err(e) => return self.say(&e.to_string()) };
        let vice = match Vice::start(&bin, &c.setup, &copies.first, &copies.disks, c.image.as_deref(), &self.place.borrow().vice()) { Ok(v) => v, Err(e) => return self.say(&e.to_string()) };
        self.port.store(vice.port, Ordering::SeqCst);
        let by_hand = vice::program(&copies.first) != "vsid" && !crate::sides::is_cartridge(&copies.first) && vice::has_cartridge(&c.setup) && c.image.is_none();
        if by_hand { self.type_run_when_loaded(vice.port, vice.monitor.clone()) }
        let says = why.map(|t| format!(" in VICE: {t}")).unwrap_or_default();
        self.show_running(c, Player::Vice(vice), copies, &says)
    }

    /// The Ultimate at this address, for running something else on it.
    fn ultimate(&self, at: Address) -> Ultimate {
        let mut last = self.last.borrow_mut();
        let u = match last.as_ref() { Some(u) if *u.at() == at => u.next(), _ => Ultimate::new(at) };
        *last = Some(u.clone());
        u
    }
    /// Runs something on the Ultimate if it is there, and in VICE if not.
    fn try_ultimate(&self, c: Chosen) {
        let Some(at) = ultimate::saved(&self.store).filter(|_| !ultimate::unfit(c.file())) else { return self.use_vice(c, Trouble::Refused) };
        if self.away.get() { return self.use_vice(c, Trouble::Silent) }
        let (u, disk) = (self.ultimate(at), is_disk(c.file()));
        self.window.set_status(format!("{}: looking for your Ultimate 64…", c.release.name).into());
        self.window.set_on_ultimate(true);
        self.window.set_asking_ultimate(true);
        *self.waiting.borrow_mut() = Some(c);
        let asked = u.clone();
        // It changes nothing, so it needn't wait for its turn.
        let turn = self.turn.get();
        self.ask_ultimate(move || asked.check(disk), move |v, there| {
            v.away.set(there == Err(Trouble::Silent));
            if v.turn.get() != turn { return }
            let Some(c) = v.waiting.borrow_mut().take() else { return };
            v.window.set_asking_ultimate(false);
            match there { Ok(()) => v.start_ultimate(u, c), Err(t) => v.use_vice(c, t) }
        })
    }
    fn start_ultimate(&self, u: Ultimate, c: Chosen) {
        let copies = match self.copies(&c) { Ok(x) => x, Err(e) => { self.window.set_on_ultimate(false); return self.say(&e.to_string()) } };
        let (first, set_aside, name, image, index) = (copies.first.clone(), copies.set_aside, c.release.name.clone(), c.image.clone(), c.index);
        self.show_running(c, Player::Ultimate(u.clone()), copies, ": sending it to your Ultimate 64…");
        let (turn, asker, busy, memory) = (self.turn.get(), self.number_opened, name.clone(), image.clone());
        let last = std::cell::Cell::new(0);
        let filled = move |percent| if last.replace(percent) != percent {
            let says = format!("{busy}: filling your Ultimate 64's memory… {percent}%");
            tell(asker, move |v| if v.turn.get() == turn { v.window.set_status(says.into()) })
        };
        let start = move || {
            let done = u.start(&first, memory.as_deref(), &filled);
            // VICE takes over, so a disk that was to be swapped in no longer matters.
            if done.is_err_and(|t| t != Trouble::Lost) { u.give_up() }
            done
        };
        self.send_errand(start, move |v, done| {
            let t = match done {
                Ok(()) => { v.say_there(); if set_aside { v.window.set_status(format!("{}{NEWER}", v.window.get_status()).into()) } return }
                Err(Trouble::Lost) => return v.window.set_status(format!("{name} may be running: {}.", Trouble::Lost).into()),
                Err(t) => t,
            };
            // It never started, so there is nothing to reset.
            let Some(r) = v.running.borrow_mut().take() else { return };
            v.turn.set(v.turn.get() + 1);
            v.use_vice(Chosen { release: r.release, files: r.files, count: r.disks.len(), index, memory: r.memory, image, setup: Setup::default(), set_aside }, t)
        })
    }
    /// Finds out whether the Ultimate is there, for the next time something is run.
    fn look_out(&self) {
        let Some(at) = ultimate::saved(&self.store) else { return self.away.set(false) };
        if self.looking_out.replace(true) { return }
        let u = Ultimate::new(at.clone());
        self.ask_ultimate(move || u.check(false), move |v, there| {
            v.looking_out.set(false);
            // It may have been given another address meanwhile.
            if ultimate::saved(&v.store) == Some(at) { v.away.set(there == Err(Trouble::Silent)) }
        })
    }
    /// Puts what the Ultimate is running in the bar.
    fn say_there(&self) {
        let Some((name, forgets)) = self.running.borrow().as_ref().map(|r| (r.release.name.clone(), ultimate::forgets(&r.files[r.index]))) else { return };
        self.window.set_status(format!("{name} on your Ultimate{}", if forgets { ". Saves made there aren't kept." } else { "" }).into())
    }
    fn use_vice(&self, c: Chosen, why: Trouble) {
        self.window.set_on_ultimate(false);
        let setup = vice::instead(&self.store, c.release.kind, c.file());
        self.start_vice(Chosen { setup, ..c }, Some(why))
    }
    /// Has the Ultimate do something once it has done all it was asked before. `then` isn't called if something else was started or stopped meanwhile.
    fn send_errand(&self, errand: impl FnOnce() -> Result<(), Trouble> + Send + 'static, then: impl FnOnce(Rc<View>, Result<(), Trouble>) + Send + 'static) {
        let (turn, asker) = (self.turn.get(), self.number_opened);
        let _ = self.errands.send(Box::new(move || { let done = errand(); tell(asker, move |v| if v.turn.get() == turn { then(v, done) }) }));
    }

    /// `says` goes after its name in the bar.
    fn show_running(&self, c: Chosen, player: Player, copies: Copies, says: &str) {
        let Chosen { release: r, files, count, index, memory, image, setup, .. } = c;
        let w = &self.window;
        // VICE's tune player has no setups, but there is something to choose if there is an Ultimate.
        let tune = vice::program(&files[index]) == "vsid" && ultimate::saved(&self.store).is_none();
        w.set_status(format!("{}{}{says}", r.name, if copies.set_aside { NEWER } else { "" }).into());
        w.set_disks(names((1..=count).map(|n| format!("Disk {n}"))));
        w.set_files(if files.len() > 1 { names(files[count..].iter().map(|f| file_name(f))) } else { ModelRc::default() });
        w.set_can_fix(files.iter().filter(|f| is_disk(f)).count() > 1);
        w.set_file_index(index as i32);
        w.set_file_name(file_name(&files[index]).into());
        w.set_memory(names(memory.iter().map(|f| file_name(f))));
        w.set_memory_name(image.as_deref().map(file_name).unwrap_or_default().into());
        w.set_setup(if tune { "" } else { setup.name.as_str() }.into());
        w.set_playing(true);
        w.set_medium(if crate::sides::is_tape(&files[index]) { Medium::Tape } else if crate::sides::is_cartridge(&files[index]) { Medium::Cartridge } else { Medium::Disk });
        w.set_running_name(r.name.as_str().into());
        w.set_running_key(r.key.as_str().into());
        *self.running.borrow_mut() = Some(Running { release: r, player, files, disks: copies.disks, index, inside: index, swaps: 0, memory, started: Instant::now() });
    }

    /// With a cartridge in, VICE loads the program but doesn't start it.
    fn type_run_when_loaded(&self, port: u16, monitor: Monitor) {
        let (now, asker) = (self.port.clone(), self.number_opened);
        std::thread::spawn(move || {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_secs(1));
                if now.load(Ordering::SeqCst) != port { return }
                if monitor.loaded().unwrap_or(false) && monitor.type_run().is_ok() { return }
            }
            tell(asker, move |v| if v.port.load(Ordering::SeqCst) == port { v.window.set_can_type_run(true) })
        });
    }

    fn vice_monitor(&self) -> Option<Monitor> { match &self.running.borrow().as_ref()?.player { Player::Vice(v) => Some(v.monitor.clone()), Player::Ultimate(_) => None } }
    /// Talks to VICE without holding up the window. `then` is told whether it worked, unless VICE was closed meanwhile.
    fn monitor(&self, job: impl FnOnce(Monitor) -> Result<()> + Send + 'static, then: impl FnOnce(&View, bool) + Send + 'static) {
        let (port, asker) = (self.port.load(Ordering::SeqCst), self.number_opened);
        let Some(monitor) = self.vice_monitor() else { return };
        std::thread::spawn(move || {
            let done = job(monitor);
            tell(asker, move |v| if v.port.load(Ordering::SeqCst) == port {
                if let Err(e) = &done { v.window.set_status(e.to_string().into()) }
                then(&v, done.is_ok())
            })
        });
    }

    /// Starts the same program again with another memory image. A disk demo starts from its first side.
    fn play_memory(&self, i: usize) {
        let Some((key, file, image)) = self.running.borrow().as_ref().and_then(|r| Some((r.release.key.clone(), r.files.get(r.index).filter(|_| r.index >= r.disks.len()).cloned(), r.memory.get(i)?.clone()))) else { return };
        self.run_with(&key, file, Some(image))
    }
    fn play_file(&self, i: usize) {
        let Some((key, file, swap)) = self.running.borrow().as_ref().and_then(|r| Some((r.release.key.clone(), r.files.get(i)?.clone(), r.disks.get(i).cloned().filter(|_| r.index < r.disks.len())))) else { return };
        let Some(copy) = swap else { return self.run(&key, Some(file)) };
        let n = self.running.borrow_mut().as_mut().map_or(0, |r| { r.index = i; r.swaps += 1; r.swaps });
        self.window.set_file_index(i as i32);
        let there = match self.running.borrow().as_ref().map(|r| &r.player) { Some(Player::Ultimate(u)) => Some(u.clone()), _ => None };
        match there {
            Some(u) => self.send_errand(move || u.insert(&copy), move |v, done| {
                v.swapped(i, n, done.is_ok());
                match done { Ok(()) => v.say_there(), Err(t) => v.window.set_status(format!("Couldn't change the disk: {t}.").into()) }
            }),
            None => self.monitor(move |m| m.insert(&copy), move |v, ok| v.swapped(i, n, ok)),
        }
    }
    /// Disk `i` went in or didn't, as the `n`th swap. If it didn't, the one that is really in is shown, unless another has been asked for since.
    fn swapped(&self, i: usize, n: usize, ok: bool) {
        let mut running = self.running.borrow_mut();
        let Some(r) = running.as_mut() else { return };
        if ok { r.inside = i } else if r.swaps == n { r.index = r.inside; self.window.set_file_index(r.inside as i32) }
    }

    // Putting disks in order

    fn fix_disks(&self) {
        let Some((r, files, disks)) = self.running.borrow().as_ref().map(|r| (r.release.clone(), r.files.clone(), r.disks.len())) else { return };
        *self.ordering_in.borrow_mut() = self.library_of(&r).and_then(|l| l.find(&r)).unwrap_or_default();
        *self.ordering.borrow_mut() = Some(r);
        *self.order.borrow_mut() = files.into_iter().enumerate().filter(|(_, f)| is_disk(f)).map(|(i, f)| (f, if i < disks { i + 1 } else { 0 })).collect();
        self.draw_order();
        self.go(Page::Disks)
    }
    fn draw_order(&self) { self.window.set_disk_files(list(self.order.borrow().iter().map(|(f, n)| FileRow { name: file_name(f).into(), disk: *n as i32 }).collect())) }
    fn toggle_disk(&self, i: usize) {
        {
            let mut o = self.order.borrow_mut();
            let last = o.iter().map(|x| x.1).max().unwrap_or(0);
            let Some(was) = o.get(i).map(|x| x.1) else { return };
            if was == 0 { o[i].1 = last + 1 } else { o[i].1 = 0; for x in o.iter_mut().filter(|x| x.1 > was) { x.1 -= 1 } }
        }
        self.draw_order()
    }
    fn save_disks(&self, automatic: bool) {
        let Some(r) = self.ordering.borrow_mut().take() else { return self.go_back() };
        let mut o: Vec<_> = self.order.borrow().iter().filter(|x| x.1 > 0).cloned().collect();
        o.sort_by_key(|x| x.1);
        let dir = self.ordering_in.borrow().clone();
        let paths: Vec<PathBuf> = o.into_iter().map(|x| x.0.strip_prefix(&dir).map(Path::to_path_buf).unwrap_or(x.0)).collect();
        let _ = if automatic || paths.is_empty() { self.store.remove("disks", &r.key) } else { self.store.put("disks", &r.key, &paths) };
        self.go_back();
        let running = self.running.borrow().as_ref().is_some_and(|x| x.release.key == r.key);
        if running { self.run(&r.key, None) }
    }

    // Settings

    fn show_setups(&self) {
        let (w, all) = (&self.window, vice::setups(&self.store));
        w.global::<Do>().set_setups(names(all.iter().map(|s| &s.name)));
        w.set_vice_setups(names(all.iter().filter(|s| !s.ultimate).map(|s| &s.name)));
        w.set_instead(vice::replacement(&self.store).name.into());
        w.set_setup_rows(list(all.iter().filter(|s| !s.ultimate).enumerate().map(|(i, s)| {
            let files: Vec<String> = [&s.config, &s.cartridge].into_iter().flatten().map(|p| file_name(p)).collect();
            let about = match i { 0 => "A plain C64 with stock settings".into(), 1 => "VICE exactly as you have saved it".into(), _ if files.is_empty() => "A plain C64".into(), _ => files.join(" and ") };
            SetupRow { name: s.name.as_str().into(), about: about.into(), fixed: i < 2 }
        }).collect()));
        let row = |kind: &str, setup: Setup| KindRow { kind: kind.into(), setup: setup.name.into() };
        let there = ultimate::saved(&self.store);
        // VICE has one way to play a tune, so there is only something to choose with an Ultimate.
        let mut kinds: Vec<KindRow> = Kind::ALL.iter().filter(|k| **k != Kind::Music || there.is_some()).map(|k| row(k.label(), vice::setup_for(&self.store, "", *k, Path::new("")))).collect();
        kinds.push(row(vice::TAPES, vice::setup_for(&self.store, "", Kind::Other, Path::new("a.tap"))));
        w.set_kind_rows(list(kinds));
        let there = there.map(|a| (a.host, a.password)).unwrap_or_default();
        // Anything half typed stays, unless another was saved.
        if w.get_ultimate_address() != there.0 { w.set_ultimate_typed(there.0.as_str().into()) }
        w.set_ultimate_address(there.0.into());
        w.set_ultimate_password(there.1.into());
        let shown = |p: Option<&Path>| p.map(|p| p.display().to_string()).unwrap_or("Not found".into()).into();
        w.set_library_place(shown(self.library.borrow().as_ref().map(|l| l.root.as_path())));
        w.set_our_place(shown(Some(&self.place.borrow().0)));
        w.set_vice_place(shown(self.vice.borrow().as_deref()));
    }
    fn add_setup(&self, name: &str) -> bool {
        let s = Setup { name: name.trim().into(), ..self.new_setup.borrow().clone() };
        if let Err(e) = vice::add_setup(&self.store, &s) { self.window.set_settings_message(e.to_string().into()); return false }
        *self.new_setup.borrow_mut() = Setup::default();
        for f in [Window::set_new_config, Window::set_new_cartridge, Window::set_settings_message] { f(&self.window, "".into()) }
        self.show_setups();
        true
    }
    /// Saves where the Ultimate is, and says whether it's there now.
    fn save_ultimate(&self, host: &str, password: &str) {
        let say = |t: &str| self.window.set_ultimate_message(t.into());
        let at = if host.trim().is_empty() { None } else { match Address::new(host, password) { Ok(a) => Some(a), Err(e) => return say(&e.to_string()) } };
        if let Err(e) = ultimate::save(&self.store, at.as_ref()) { return say(&e.to_string()) }
        self.show_setups();
        self.away.set(false);
        let Some(at) = at else { return say("Removed") };
        say("Saved. Looking for it…");
        let u = Ultimate::new(at.clone());
        self.ask_ultimate(move || u.check(true), move |v, there| {
            if ultimate::saved(&v.store) != Some(at) { return }
            v.away.set(there == Err(Trouble::Silent));
            let says = match there { Ok(()) => "Saved, and it's there.".into(), Err(t) => format!("Saved, but {t}.") };
            let unused = if vice::wants_ultimate(&v.store) { "" } else { " Nothing is set to run on it yet. Choose Ultimate 64 for demos, games and so on above." };
            v.window.set_ultimate_message(format!("{says}{unused}").into())
        })
    }
    fn find_ultimate(&self) {
        self.window.set_ultimate_message("Looking…".into());
        self.ask_ultimate(|| ultimate::find(Duration::from_secs(2)), |v, found| {
            let says = match &found[..] {
                [] => "Nothing answered. Is it on, and on this network? You can type its address instead.".into(),
                [(at, what)] => { v.window.set_ultimate_typed(at.into()); format!("Found {what}. Click Save to use it.") }
                many => format!("Found more than one, so type the address of yours: {}", many.iter().map(|(at, what)| format!("{at} ({what})")).collect::<Vec<_>>().join(", ")),
            };
            v.window.set_ultimate_message(says.into())
        })
    }
    /// Asks the Ultimate something without holding up the window.
    fn ask_ultimate<T: Send + 'static>(&self, ask: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(Rc<View>, T) + Send + 'static) {
        let asker = self.number_opened;
        std::thread::spawn(move || { let t = ask(); tell(asker, move |v| then(v, t)) });
    }
    fn choose(&self, folder: bool, then: impl FnOnce(Rc<View>, PathBuf) + 'static) {
        let me = self.me.clone();
        let _ = slint::spawn_local(async move {
            let d = rfd::AsyncFileDialog::new();
            let picked = if folder { d.pick_folder().await } else { d.pick_file().await };
            if let (Some(p), Some(v)) = (picked, me.upgrade()) { then(v, p.path().into()) }
        });
    }
}
