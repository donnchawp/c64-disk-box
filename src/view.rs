//! The window: shows what the store knows and passes slow work to the worker.
use crate::{capture::day, csdb::{all_remembered, contact, page, remembered, screenshot_name, set_contact, Csdb, Fetch}, discs::*, index::{plain, Found, Group, Item, Query, MOST}, indexer::{self, Reader, Report, Search, Shared, Tell}, library::{self, Library}, model::*, note, place::{self, Place}, saves, shelf::{self, What}, sides::{is_disk, sides}, store::Store, vice::{self, Monitor, Setup, Vice}, worker::{hide_missing, Ask, Keeper, News}};
use anyhow::{Context, Result};
use slint::{ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, rc::{Rc, Weak}, sync::{atomic::{AtomicU16, Ordering}, mpsc::{channel, Sender}, Arc, PoisonError}, time::{Duration, Instant, SystemTime}};

#[allow(clippy::all, dead_code)]
mod ui { slint::include_modules!(); }
pub use ui::{App as Window, Do, Page};
use ui::{Disk, DiskBox, FileRow, KindRow, Line, Row, SetupRow, Tile};

/// Pictures kept in memory; the rest are read again when needed.
const PICTURES: usize = 80;
/// How long before asking about the same release again.
const ASK_AGAIN: Duration = Duration::from_secs(120);
/// Marks a tile that opens a game's versions.
const VERSIONS: &str = "versions of ";
/// The same, for a search result.
const FAMILY: &str = "family ";
/// Someone still typing isn't looking at the results yet.
const TYPING: Duration = Duration::from_millis(700);

#[derive(Clone, Default)]
struct Card { releases: Vec<Release>, reason: String, place: u32, new: bool }

struct Running { release: Release, vice: Option<Vice>, files: Vec<PathBuf>, disks: Vec<PathBuf>, index: usize, started: Instant }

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
    back: RefCell<Vec<(Page, SharedString)>>,
    /// Every release that has a tile, so a click can find it.
    known: RefCell<HashMap<String, Release>>,
    details: RefCell<HashMap<u32, Details>>,
    liked: RefCell<HashSet<String>>,
    starred: RefCell<HashSet<String>>,
    pictures: RefCell<HashMap<String, (Image, u64)>>,
    clock: Cell<u64>,
    asked: RefCell<HashMap<String, Instant>>,
    wanted: RefCell<Vec<Release>>,
    picks: RefCell<Vec<Card>>,
    in_box: Rc<Rows>,
    in_party: Rc<Rows>,
    versions: Rc<Rows>,
    filter: RefCell<Filter>,
    running: RefCell<Option<Running>>,
    /// The monitor port of the VICE now running, so helpers for an earlier one stop.
    port: Arc<AtomicU16>,
    order: RefCell<Vec<(PathBuf, usize)>>,
    /// The release whose disks are being put in order.
    ordering: RefCell<Option<Release>>,
    new_setup: RefCell<Setup>,
    timers: RefCell<Vec<Timer>>,
    /// Collections the warning is about.
    missing: RefCell<Vec<String>>,
    search: Sender<Search>,
    reader: Sender<Tell>,
    pub(crate) shared: Arc<Shared>,
    in_found: Rc<Lines>,
    in_group: Rc<Lines>,
    /// What the search page, the group page and the versions page should show.
    looking: RefCell<Option<Query>>,
    group: RefCell<Option<Query>>,
    family: RefCell<Option<String>>,
    /// Where to return to when the search is cleared. There while a search is on.
    before: RefCell<Option<Before>>,
    typed: Cell<Option<Instant>>,
    /// The next results are for something newly typed.
    fresh: Cell<bool>,
    fresh_group: Cell<bool>,
    /// Collections read so far, and how many there are to read.
    reading: Cell<Option<(usize, usize)>>,
}
type Before = (Page, SharedString, Vec<(Page, SharedString)>);

/// Which group a row belongs to, and which of its cards it holds. A heading holds none.
type Span = (usize, Option<(usize, usize)>);

/// Rows of tiles, built only when they come on screen.
struct Rows { page: Page, view: Weak<View>, groups: RefCell<Vec<(String, Vec<Card>)>>, rows: RefCell<Vec<Span>>, notify: ModelNotify }
impl Rows {
    fn new(page: Page, view: &Weak<View>) -> Rc<Rows> { Rc::new(Rows { page, view: view.clone(), groups: RefCell::default(), rows: RefCell::default(), notify: ModelNotify::default() }) }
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
    fn row_count(&self) -> usize { self.rows.borrow().len() }
    fn row_data(&self, i: usize) -> Option<Row> {
        let (g, span) = *self.rows.borrow().get(i)?;
        let groups = self.groups.borrow();
        let (header, cards) = groups.get(g)?;
        Some(match span {
            None => Row { header: header.into(), tiles: ModelRc::default() },
            Some((a, b)) => { let v = self.view.upgrade()?; Row { header: "".into(), tiles: list(cards[a..b].iter().map(|c| v.tile(c, self.page)).collect()) } }
        })
    }
    fn model_tracker(&self) -> &dyn ModelTracker { &self.notify }
}

enum Shown { Heading(String), Group(Group), Item(Item) }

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
    fn row_data(&self, i: usize) -> Option<Line> {
        let (v, lines) = (self.view.upgrade()?, self.lines.borrow());
        Some(match lines.get(i)? {
            Shown::Heading(h) => Line { header: h.into(), ..Default::default() },
            Shown::Group(g) => Line { group: g.name.as_str().into(), count: plural(g.releases, "release").into(), liked: v.liked.borrow().contains(&g.name), ..Default::default() },
            Shown::Item(i) => {
                let mut tile = v.tile(&Card { releases: vec![i.release.clone()], ..Default::default() }, self.page);
                // One version having no files says nothing about the others.
                if i.versions > 1 { (tile.key, tile.versions, tile.empty, tile.group) = (format!("{FAMILY}{}", i.family).into(), i.versions as i32, false, "".into()) }
                Line { kind: i.release.kind.label().into(), tile, ..Default::default() }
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
fn plural(n: usize, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }

thread_local! { static VIEW: RefCell<Weak<View>> = RefCell::default(); }
/// Runs something in the window's own thread.
fn tell(f: impl FnOnce(Rc<View>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || if let Some(v) = VIEW.with(|v| v.borrow().upgrade()) { f(v) });
}

/// Opens the app. `home` is where Assembly64 keeps its settings, `place` is ours.
pub fn open<F: Fetch + Send + 'static>(home: &Path, place: Place, fetch: F, gap: Duration) -> Result<Rc<View>> {
    let file = place.db();
    let store = Store::open(&file).context("can't open the app's own data")?;
    let library = match store.get::<PathBuf>("settings", "library") {
        Some(root) => Some(Library { root, folders: library::folders(home) }),
        None => Library::detect(home),
    };
    let bin = store.get("settings", "vice").or_else(|| vice::find(home));
    let (ask, asks) = channel();
    let keeper = Keeper::new(Store::open(&file)?, library.clone(), Csdb::new(fetch, gap), home.join(".assembly64/tmp"), place.pictures());
    let ((search, searches), (reader, told), shared) = (channel(), channel(), Arc::new(Shared::default()));
    let index = Reader { db: file, library: library.clone(), file: place.index(), shared: shared.clone() };
    let window = Window::new()?;
    let v = Rc::new_cyclic(|me| View {
        window, me: me.clone(), home: home.into(), place: RefCell::new(place), library: RefCell::new(library), vice: RefCell::new(bin), ask,
        what: RefCell::default(), back: RefCell::default(), known: RefCell::default(),
        details: RefCell::new(all_remembered(&store)),
        liked: RefCell::new(store.all::<bool>("liked").into_iter().map(|l| l.0).collect()),
        starred: RefCell::new(store.all::<Release>(shelf::RELEASES).into_iter().map(|l| l.0).collect()),
        pictures: RefCell::default(), clock: Cell::default(), asked: RefCell::default(), wanted: RefCell::default(), picks: RefCell::default(),
        in_box: Rows::new(Page::Box, me), in_party: Rows::new(Page::Tiles, me), versions: Rows::new(Page::Versions, me),
        filter: RefCell::new(Filter { recent: true, ..Default::default() }),
        running: RefCell::default(), port: Arc::default(), order: RefCell::default(), ordering: RefCell::default(), new_setup: RefCell::default(), timers: RefCell::default(), missing: RefCell::default(),
        search, reader, shared, in_found: Lines::new(Page::Found, me), in_group: Lines::new(Page::Group, me),
        looking: RefCell::default(), group: RefCell::default(), family: RefCell::default(), before: RefCell::default(), typed: Cell::default(), fresh: Cell::default(), fresh_group: Cell::default(), reading: Cell::default(), store,
    });
    VIEW.with(|x| *x.borrow_mut() = Rc::downgrade(&v));
    v.connect();
    v.start_timers();
    // Saves from a game that was still running when the app closed.
    if let Err(e) = saves::settle(&v.store, &v.place.borrow()) { v.say(&e.to_string()) }
    v.show_setups();
    v.show_shelf("");
    let newest = v.store.versions().into_iter().map(|x| x.0).find(|x| v.store.get::<Disc>("disc", x).is_some());
    match newest {
        Some(n) => v.show(What::Mixed(n)),
        None => v.say_empty("Looking for updates…", ""),
    }
    std::thread::spawn(move || keeper.run(asks, |n| tell(move |v| v.news(n))));
    let (at, about) = (index.file.clone(), index.shared.clone());
    std::thread::spawn(move || indexer::answer(at, about, searches, |r| tell(move |v| v.report(r))));
    std::thread::spawn(move || index.run(told, |r| tell(move |v| v.report(r))));
    Ok(v)
}

impl View {
    /// Closes VICE and keeps anything saved.
    pub fn close(&self) { self.stop() }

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
        act!(on_run_with, |v, key, setup| { let _ = vice::choose_for_release(&v.store, &key, &setup); v.run(&key, None) });
        act!(on_visit, |v, key| {
            let key = key.strip_prefix(VERSIONS).unwrap_or(&key);
            let id = v.known.borrow().get(key).and_then(|r| r.id);
            if let Some(id) = id { v.browse("release", id) }
        });
        act!(on_star, |v, key| v.star(&key));
        act!(on_like, |v, group| v.like(&group));
        on!(on_search_shelf, |v, t| { v.show_shelf(&t); v.look_for(&t) });
        act!(on_open_group, |v, name| v.open_group(&name));
        on!(on_set_found_kind, |v, k| { v.window.set_found_kind(k); let t = v.window.get_shelf_search(); v.look_for(&t) });
        on!(on_set_group_kind, |v, k| { v.window.set_group_kind(k); let name = v.window.get_group_heading(); v.look_at_group(&name) });
        on!(on_open, |v, id| if let Ok(what) = serde_json::from_str(&id) { v.show(what) });
        on!(on_visit_party, |v| {
            let name = match &*v.what.borrow() { Some(What::Party { name, .. }) => name.clone(), _ => return };
            if let Some(id) = v.store.get::<u32>("party", &name) { v.browse("event", id) }
        });
        on!(on_back, |v| v.go_back());
        on!(on_another, |v| if let Some(What::Mixed(version)) = v.what.borrow().clone() { 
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
        on!(on_cols_changed, |v, n| for r in [&v.in_box, &v.in_party, &v.versions] { r.lay_out(n as usize) });
        on!(on_play_file, |v, i| v.play_file(i as usize));
        on!(on_play_setup, |v, name| {
            let Some((key, file)) = v.running.borrow().as_ref().map(|r| (r.release.key.clone(), r.files[r.index].clone())) else { return };
            let _ = vice::choose_for_release(&v.store, &key, &name);
            v.run(&key, Some(file))
        });
        on!(on_type_run, |v| { v.window.set_can_type_run(false); v.monitor(|m| m.type_run()) });
        on!(on_close_vice, |v| v.stop());
        on!(on_fix_disks, |v| v.fix_disks());
        on!(on_toggle_disk, |v, i| v.toggle_disk(i as usize));
        on!(on_save_disks, |v, automatic| v.save_disks(automatic));
        on!(on_hide_missing, |v| if hide_missing(&v.store, &v.missing.borrow()).is_ok() { v.window.set_missing("".into()) });
        on!(on_open_settings, |v| { v.window.set_settings_message("".into()); v.window.set_email_message("".into()); v.go(Page::Settings) });
        on!(on_save_email, |v, t| match set_contact(&v.store, &t) {
            Ok(()) => { v.asked.borrow_mut().clear(); v.window.set_email(contact(&v.store).unwrap_or_default().into()); v.window.set_email_message("Saved".into()) }
            Err(e) => v.window.set_email_message(e.to_string().into()),
        });
        on!(on_remove_setup, |v, name| { let _ = vice::remove_setup(&v.store, &name); v.show_setups() });
        on!(on_kind_setup, |v, kind, name| if let Some(k) = Kind::ALL.into_iter().find(|k| k.label() == kind.as_str()) { let _ = vice::choose_for_kind(&v.store, k, &name); });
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
        w.set_found_lines(self.in_found.clone().into());
        w.set_group_lines(self.in_group.clone().into());
        w.set_email(contact(&self.store).unwrap_or_default().into());
    }

    fn start_timers(&self) {
        let (quit, looks) = (Timer::default(), Timer::default());
        let me = self.me.clone();
        quit.start(TimerMode::Repeated, Duration::from_millis(500), move || if let Some(v) = me.upgrade() { v.notice_quit() });
        let me = self.me.clone();
        // Tiles ask as they are drawn; send those together.
        looks.start(TimerMode::Repeated, Duration::from_millis(250), move || if let Some(v) = me.upgrade() {
            if v.typed.get().is_some_and(|t| t.elapsed() < TYPING) { return }
            let w = v.wanted.take();
            if !w.is_empty() { let _ = v.ask.send(Ask::Show(w)); }
        });
        let me = self.me.clone();
        // Tiles still waiting for a picture ask again now and then.
        let again = Timer::default();
        again.start(TimerMode::Repeated, ASK_AGAIN + Duration::from_secs(5), move || if let Some(v) = me.upgrade() { v.redraw(|r| v.detail(r).is_none_or(|d| d.image_url.is_some())) });
        *self.timers.borrow_mut() = vec![quit, looks, again];
    }

    fn news(&self, n: News) {
        match n {
            News::Moved { from, to } => {
                // Wait until the index isn't being written, but not here, or the window would freeze.
                let shared = self.shared.clone();
                std::thread::spawn(move || {
                    drop(shared.busy.lock().unwrap_or_else(PoisonError::into_inner));
                    tell(move |v| v.finish_move(from, to))
                });
            }
            News::Missing(names) => {
                let more = names.len().saturating_sub(4);
                let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
                self.window.set_missing(shown.into());
                *self.missing.borrow_mut() = names
            }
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
                let here = What::Mixed(version);
                let (first, open) = { let w = self.what.borrow(); (w.is_none(), *w == Some(here.clone())) };
                let page = self.window.get_page();
                if open && page != Page::Mixed {
                    // Change the disc without leaving the page being used.
                    if let What::Mixed(version) = &here { self.fill_mixed(version, self.store.get("disc", version).unwrap_or_default()) }
                    self.window.set_disc_starred(shelf::starred(&self.store, &here));
                } else if open || first {
                    let (searching, back, looking) = (self.before.borrow().is_some(), self.back.borrow().clone(), self.looking.borrow().clone());
                    self.show(here);
                    if searching {
                        // It is there when the search is cleared.
                        *self.before.borrow_mut() = Some((self.window.get_page(), self.window.get_heading(), vec![]));
                        *self.back.borrow_mut() = back;
                        *self.looking.borrow_mut() = looking;
                        self.window.set_page(page)
                    }
                    else if page == Page::Settings { self.go(page) }
                }
            }
            News::Looked(key) => {
                let id = self.known.borrow().get(&key).and_then(|r| r.id);
                if let Some((id, d)) = id.and_then(|i| Some((i, remembered(&self.store, i)?))) { self.details.borrow_mut().insert(id, d); }
                self.redraw(|r| r.key == key)
            }
            News::Party(name, compos) => {
                if !matches!(&*self.what.borrow(), Some(What::Party { name: n, .. }) if *n == name) { return }
                let (all, new) = compos.iter().flat_map(|c| &c.1).fold((0, 0), |(a, n), e| (a + 1, n + e.new as usize));
                self.remember(compos.iter().flat_map(|c| c.1.iter().map(|e| &e.release)));
                self.window.set_summary(format!("{} in your library, {new} of them new in this update", plural(all, "release")).into());
                let groups = compos.into_iter().map(|(c, e)| (c, e.into_iter().map(|e| Card { releases: vec![e.release], place: e.place, new: e.new, ..Default::default() }).collect())).collect();
                self.window.set_party_on_csdb(self.store.has("party", &name));
                self.in_party.set(groups, self.columns())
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
        let w = &self.window;
        if plain(text).is_empty() {
            *self.looking.borrow_mut() = None;
            let Some((page, heading, back)) = self.before.take() else { return };
            if matches!(w.get_page(), Page::Found | Page::Group | Page::Versions) {
                *self.back.borrow_mut() = back;
                w.set_heading(heading);
                w.set_page(page);
                self.redraw(|_| true)
            } else {
                // Something else is open in front, such as Settings.
                let mut back: Vec<_> = back.into_iter().chain([(page, heading)]).collect();
                while back.last().is_some_and(|b| b.0 == w.get_page()) { back.pop(); }
                *self.back.borrow_mut() = back;
            }
            return
        }
        self.typed.set(Some(Instant::now()));
        self.fresh.set(true);
        let back = self.back.take();
        if self.before.borrow().is_none() { *self.before.borrow_mut() = Some((w.get_page(), w.get_heading(), back)) }
        let q = Query::Text { text: text.into(), kind: Self::kind(w.get_found_kind()) };
        *self.looking.borrow_mut() = Some(q.clone());
        w.set_page(Page::Found);
        self.ask_for(q)
    }
    fn open_group(&self, name: &str) {
        self.window.set_group_kind(0);
        self.window.set_group_heading(name.into());
        self.window.set_group_summary("".into());
        self.in_group.set(vec![]);
        self.go(Page::Group);
        self.look_at_group(name)
    }
    fn look_at_group(&self, name: &str) {
        let q = Query::Group { name: name.into(), kind: Self::kind(self.window.get_group_kind()) };
        *self.group.borrow_mut() = Some(q.clone());
        self.fresh_group.set(true);
        self.ask_for(q)
    }

    fn report(&self, r: Report) {
        let w = &self.window;
        match r {
            Report::Reading(now) => { self.reading.set(now); self.search_again() }
            Report::Changed(moved) => {
                *self.starred.borrow_mut() = self.store.all::<Release>(shelf::RELEASES).into_iter().map(|l| l.0).collect();
                // What is on screen or running still has the old keys.
                for (old, new) in moved {
                    let on = self.starred.borrow().contains(&new);
                    if on { self.starred.borrow_mut().insert(old.clone()); }
                    let mut known = self.known.borrow_mut();
                    if let Some(r) = known.get_mut(&old) { r.key = new.clone(); let r = r.clone(); known.entry(new.clone()).or_insert(r); }
                    if let Some(r) = self.running.borrow_mut().as_mut().filter(|r| r.release.key == old) { r.release.key = new.clone() }
                    if let Some(r) = self.ordering.borrow_mut().as_mut().filter(|r| r.key == old) { r.key = new }
                }
                self.show_shelf_again();
                self.search_again()
            }
            Report::Found(q, f) => match &q {
                Query::Text { .. } if *self.looking.borrow() == Some(q.clone()) => {
                    // What was only typed past needn't be looked up.
                    for r in self.wanted.take() { self.asked.borrow_mut().remove(&r.key); }
                    self.show_found(f);
                    // Stay in place if only the library changed.
                    if self.fresh.take() { w.set_found_stamp(w.get_found_stamp() + 1) }
                }
                Query::Group { .. } if *self.group.borrow() == Some(q.clone()) => {
                    self.remember(f.items.iter().map(|i| &i.release));
                    w.set_group_summary(plural(f.all_items, "release").into());
                    self.in_group.set(f.items.into_iter().map(Shown::Item).collect());
                    if self.fresh_group.take() { w.set_group_stamp(w.get_group_stamp() + 1) }
                }
                Query::Versions(family) if self.family.borrow().as_ref() == Some(family) => {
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

    fn show_found(&self, f: Found) {
        self.remember(f.items.iter().chain(&f.close).map(|i| &i.release));
        let nothing = f.items.is_empty() && f.groups.is_empty();
        let mut says = vec![];
        if nothing { says.push("Nothing in your library has that name.".to_string()) }
        else if f.all_items > MOST { says.push(format!("The first {MOST} of {} items. Type more to narrow them down.", f.all_items)) }
        if let Some((n, of)) = self.reading.get() { says.push(format!("Still reading your library ({n} of {of} collections read), so there may be more.")) }
        else if self.window.get_updating() { says.push("Assembly64 is updating, so the newest things may be missing.".into()) }
        else if !self.connected() { says.push("Your library isn't connected, so nothing can be run.".into()) }
        self.window.set_found_summary(says.join(" ").into());
        let mut lines = vec![];
        let mut add = |heading: String, groups: Vec<Group>, items: Vec<Item>| {
            if groups.is_empty() && items.is_empty() { return }
            lines.push(Shown::Heading(heading));
            lines.extend(groups.into_iter().map(Shown::Group));
            lines.extend(items.into_iter().map(Shown::Item));
        };
        let some = f.groups.len();
        add(if f.all_groups > some { format!("Groups ({some} of {})", f.all_groups) } else { "Groups".into() }, f.groups, vec![]);
        add(format!("Items ({})", f.all_items), vec![], f.items);
        add("Close matches".into(), f.close_groups, f.close);
        self.in_found.set(lines)
    }

    fn browse(&self, kind: &str, id: u32) {
        if open::that_detached(page(kind, id)).is_err() { self.say("Couldn't open your browser.") }
    }

    // Finding things

    fn connected(&self) -> bool { self.library.borrow().as_ref().is_some_and(|l| l.connected()) }
    fn columns(&self) -> usize { self.window.get_cols().max(1) as usize }
    fn remember<'a>(&self, r: impl Iterator<Item = &'a Release>) { self.known.borrow_mut().extend(r.map(|r| (r.key.clone(), r.clone()))) }
    fn detail(&self, r: &Release) -> Option<Details> { self.details.borrow().get(&r.id?).cloned() }

    fn tile(&self, c: &Card, page: Page) -> Tile {
        let Some(r) = c.releases.first() else { return Tile::default() };
        let d = self.detail(r).unwrap_or_default();
        let many = c.releases.len() > 1;
        let empty = |r: &Release| self.store.get::<bool>("empty", &r.key).unwrap_or(false);
        let name = d.image_url.clone().or_else(|| self.store.get("picture", &r.id?.to_string())).and_then(|u| screenshot_name(&u));
        let image = name.and_then(|n| self.picture(&n));
        // Pages stay alive behind the one on show, but only that one may ask. An empty folder may have been filled since.
        if self.window.get_page() == page && (image.is_none() || self.store.get::<bool>("empty", &r.key) != Some(false)) { self.want(r) }
        let note = match (r.id, self.detail(r)) {
            _ if self.window.get_email().is_empty() => "",
            (Some(_), Some(d)) if d.image_url.is_none() => "No screenshot",
            (Some(_), _) => "Loading…",
            (None, _) => "",
        };
        let year = if r.year > 0 { r.year.to_string() } else { String::new() };
        Tile {
            key: if many { format!("{VERSIONS}{}", r.key) } else { r.key.clone() }.into(),
            name: r.name.as_str().into(), group: r.group.as_str().into(),
            date: d.date.map(|d| shelf::pretty(&d)).unwrap_or(year).into(), reason: c.reason.as_str().into(),
            place: c.place as i32, is_new: c.new, ai: d.ai, empty: c.releases.iter().all(empty), versions: c.releases.len() as i32, note: note.into(), on_csdb: r.id.is_some(),
            starred: self.starred.borrow().contains(&r.key), liked: self.liked.borrow().contains(&r.group),
            has_image: image.is_some(), image: image.unwrap_or_default(),
        }
    }

    /// Asks the worker about a release on screen, but not over and over.
    fn want(&self, r: &Release) {
        let mut asked = self.asked.borrow_mut();
        if asked.get(&r.key).is_some_and(|t| t.elapsed() < ASK_AGAIN) { return }
        asked.insert(r.key.clone(), Instant::now());
        self.wanted.borrow_mut().push(r.clone())
    }

    fn picture(&self, name: &str) -> Option<Image> {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        let mut held = self.pictures.borrow_mut();
        if let Some(p) = held.get_mut(name) { p.1 = now; return Some(p.0.clone()) }
        let i = image::load_from_memory(&fs::read(self.place.borrow().pictures().join(name)).ok()?).ok()?.to_rgba8();
        let i = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(i.as_raw(), i.width(), i.height()));
        if held.len() >= PICTURES { if let Some(old) = held.iter().min_by_key(|p| p.1 .1).map(|p| p.0.clone()) { held.remove(&old); } }
        held.insert(name.into(), (i.clone(), now));
        Some(i)
    }

    // Pages

    fn go(&self, page: Page) {
        let here = self.window.get_page();
        if here == page { return }
        self.back.borrow_mut().push((here, self.window.get_heading()));
        self.window.set_page(page)
    }
    fn go_back(&self) {
        let Some((page, heading)) = self.back.borrow_mut().pop() else { return };
        self.window.set_heading(heading);
        self.window.set_page(page);
        self.redraw(|_| true)
    }
    fn say_empty(&self, heading: &str, summary: &str) {
        self.window.set_heading(heading.into());
        self.window.set_summary(summary.into());
        if let Some(b) = self.before.borrow_mut().as_mut() { *b = (Page::Empty, heading.into(), vec![]) }
        else if self.window.get_page() != Page::Settings { self.window.set_page(Page::Empty) }
        else { *self.back.borrow_mut() = vec![(Page::Empty, heading.into())] }
    }

    fn show_shelf(&self, search: &str) {
        let boxes = shelf::boxes(&self.store, search);
        if !search.is_empty() { if let Some(b) = boxes.first() { self.window.set_open_box(b.name.as_str().into()) } }
        self.window.set_boxes(list(boxes.into_iter().map(|b| DiskBox {
            name: b.name.into(),
            disks: list(b.disks.into_iter().map(|d| Disk { id: id_of(&d.what), title: d.title.into(), subtitle: d.subtitle.into(), look: match d.what { What::Mixed(_) => 0, What::Party { .. } => 1, _ => 2 } }).collect()),
        }).collect()));
    }
    fn show_shelf_again(&self) { let t = self.window.get_shelf_search(); self.show_shelf(&t) }

    /// Opens a disc.
    fn show(&self, what: What) {
        let w = &self.window;
        *self.what.borrow_mut() = Some(what.clone());
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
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
                let What::Mixed(version) = &k.what else { return };
                self.show_mixed(version, &k.title, k.disc, true)
            }
            What::Party { version, name } => {
                self.in_party.set(vec![], self.columns());
                w.set_heading(name.as_str().into());
                w.set_summary("Finding every entry in your library…".into());
                w.set_can_star(true);
                w.set_party_on_csdb(self.store.has("party", name));
                w.set_tile_stamp(w.get_tile_stamp() + 1);
                w.set_page(Page::Tiles);
                let _ = self.ask.send(Ask::Party { version: version.clone(), name: name.clone() });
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
        let picks = disc.picks.iter().filter_map(|p| Some(Card { releases: vec![all.iter().find(|r| r.key == p.key)?.clone()], reason: p.reason.clone(), ..Default::default() })).collect();
        *self.picks.borrow_mut() = picks;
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
            What::Mixed(v) | What::Party { version: v, .. } => Some(v.clone()),
            What::Kept(k) => match self.store.get::<shelf::Kept>(shelf::DISCS, k)?.what { What::Mixed(v) => Some(v), _ => None },
            What::Favourites => None,
        }
    }
    fn open_box(&self) {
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
        for r in [&self.in_box, &self.in_party, &self.versions] { r.refresh(&about) }
        for l in [&self.in_found, &self.in_group] { l.refresh(|s| matches!(s, Shown::Item(i) if about(&i.release))) }
    }

    // Stars and hearts

    fn star(&self, key: &str) {
        let Some(r) = self.known.borrow().get(key).cloned() else { return };
        let Ok(on) = shelf::star_release(&self.store, &r) else { return };
        for k in [key, r.key.as_str()] { if on { self.starred.borrow_mut().insert(k.into()); } else { self.starred.borrow_mut().remove(k); } }
        self.redraw(|r| r.key == key);
        self.show_shelf_again()
    }
    fn star_disc(&self) {
        let Some(what) = self.what.borrow().clone() else { return };
        let _ = match &what {
            What::Mixed(v) => shelf::star_mixed(&self.store, v).map(drop),
            What::Party { version, name } => shelf::star_party(&self.store, version, name).map(drop),
            // Taking the star off a kept disc puts it away, so go back to its update.
            What::Kept(key) => {
                let v = self.version();
                let _ = self.store.remove(shelf::DISCS, key);
                if let Some(v) = v { self.show(What::Mixed(v)) }
                Ok(())
            }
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
        if let Some(f) = key.strip_prefix(FAMILY) {
            *self.family.borrow_mut() = Some(f.into());
            return self.ask_for(Query::Versions(f.into()))
        }
        let Some(first) = key.strip_prefix(VERSIONS) else { return self.run(key, None) };
        let cards = self.in_box.groups.borrow().iter().flat_map(|g| &g.1).find(|c| c.releases[0].key == first).cloned();
        let Some(c) = cards else { return };
        self.window.set_versions_heading(format!("Versions of {}", c.releases[0].name).into());
        self.versions.set(vec![(String::new(), c.releases.into_iter().map(|r| Card { releases: vec![r], ..Default::default() }).collect())], self.columns());
        self.go(Page::Versions)
    }

    fn say(&self, text: &str) {
        let w = &self.window;
        w.set_playing(false); w.set_disks(ModelRc::default()); w.set_files(ModelRc::default()); w.set_can_type_run(false);
        w.set_status(text.into())
    }
    fn stop(&self) {
        self.port.store(0, Ordering::SeqCst);
        let old = self.running.borrow_mut().take().and_then(|r| r.vice);
        // Waits for VICE, so that its disks are complete before they are used again.
        drop(old);
        self.say("");
        if let Err(e) = saves::settle(&self.store, &self.place.borrow()) { self.say(&e.to_string()) }
    }
    fn notice_quit(&self) {
        let early = {
            let mut running = self.running.borrow_mut();
            let Some(r) = running.as_mut() else { return };
            if !r.vice.as_mut().is_some_and(|v| v.has_quit()) { return }
            r.started.elapsed() < Duration::from_secs(3)
        };
        self.stop();
        if early { self.say("VICE closed as soon as it started. Try another setup.") }
    }

    /// The release's folder, and its disks in the order the user saved or as worked out.
    fn disks_of(&self, r: &Release, files: &[PathBuf]) -> Vec<PathBuf> {
        let saved: Option<Vec<PathBuf>> = self.store.get("disks", &r.key);
        // Saved without the library's own folder, so moving the library keeps them.
        saved.map(|s| s.iter().filter_map(|n| files.iter().find(|f| f.ends_with(n)).cloned()).collect::<Vec<_>>()).filter(|s| !s.is_empty()).unwrap_or_else(|| sides(files, &r.name))
    }

    fn run(&self, key: &str, file: Option<PathBuf>) {
        let Some(r) = self.known.borrow().get(key).cloned() else { return };
        self.stop();
        if !self.connected() { return self.say("Connect the drive with your Assembly64 library to run this.") }
        let Some(bin) = self.vice.borrow().clone() else { return self.say("Choose where VICE is in Settings to run this.") };
        let all = self.library.borrow().as_ref().map(|l| l.files(&r)).unwrap_or_default();
        let disks = self.disks_of(&r, &all);
        let count = disks.len();
        let mut files = disks.clone();
        files.extend(all.iter().filter(|f| !disks.contains(f)).cloned());
        let index = file.and_then(|f| files.iter().position(|x| *x == f)).unwrap_or(0);
        let Some(first) = files.get(index).cloned() else { return self.say(&format!("Assembly64 has no files for {}.", r.name)) };
        let setup = vice::setup_for(&self.store, &r.key, r.kind);
        let dir = self.library.borrow().as_ref().and_then(|l| l.find(&r)).unwrap_or_default();
        // Every side, so any can be swapped in. A file that isn't a side runs alone.
        let mut wanted = disks.clone();
        if index >= count { wanted.push(first) }
        let ready = match saves::begin(&self.store, &self.place.borrow(), &r, &dir, &wanted) { Ok(x) => x, Err(e) => return self.say(&e.to_string()) };
        let mut copies = ready.disks;
        let first = copies.get(index.min(count)).cloned().unwrap_or_default();
        copies.truncate(count);
        let disks = copies;
        let vice = match Vice::start(&bin, &setup, &first, &disks, &self.place.borrow().vice()) { Ok(v) => v, Err(e) => return self.say(&e.to_string()) };
        self.port.store(vice.port, Ordering::SeqCst);

        let w = &self.window;
        let tune = vice::program(&first) == "vsid";
        w.set_status(if ready.set_aside { format!("{} (a newer version, so your old saves were set aside)", r.name) } else { r.name.clone() }.into());
        w.set_disks(names((1..=count).map(|n| format!("Disk {n}"))));
        w.set_files(if files.len() > 1 { names(files[count..].iter().map(|f| file_name(f))) } else { ModelRc::default() });
        w.set_can_fix(files.iter().filter(|f| is_disk(f)).count() > 1);
        w.set_file_index(index as i32);
        w.set_file_name(file_name(&files[index]).into());
        w.set_setup(if tune { "" } else { setup.name.as_str() }.into());
        w.set_playing(true);
        if !tune && crate::sides::extension(&first) != "crt" && vice::has_cartridge(&setup) { self.type_run_when_loaded(vice.port) }
        *self.running.borrow_mut() = Some(Running { release: r, vice: Some(vice), files, disks, index, started: Instant::now() });
    }

    /// With a cartridge in, VICE loads the program but doesn't start it.
    fn type_run_when_loaded(&self, port: u16) {
        let now = self.port.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_secs(1));
                if now.load(Ordering::SeqCst) != port { return }
                if Monitor(port).loaded().unwrap_or(false) && Monitor(port).type_run().is_ok() { return }
            }
            tell(move |v| if v.port.load(Ordering::SeqCst) == port { v.window.set_can_type_run(true) })
        });
    }

    /// Talks to VICE without holding up the window.
    fn monitor(&self, job: impl FnOnce(Monitor) -> Result<()> + Send + 'static) {
        let port = self.port.load(Ordering::SeqCst);
        if port == 0 { return }
        std::thread::spawn(move || if let Err(e) = job(Monitor(port)) {
            tell(move |v| if v.port.load(Ordering::SeqCst) == port { v.window.set_status(e.to_string().into()) })
        });
    }

    fn play_file(&self, i: usize) {
        let Some((key, file, swap)) = self.running.borrow().as_ref().and_then(|r| Some((r.release.key.clone(), r.files.get(i)?.clone(), r.disks.get(i).cloned().filter(|_| r.index < r.disks.len())))) else { return };
        let Some(copy) = swap else { return self.run(&key, Some(file)) };
        if let Some(r) = self.running.borrow_mut().as_mut() { r.index = i }
        self.window.set_file_index(i as i32);
        self.monitor(move |m| m.insert(&copy))
    }

    // Putting disks in order

    fn fix_disks(&self) {
        let Some((r, files, disks)) = self.running.borrow().as_ref().map(|r| (r.release.clone(), r.files.clone(), r.disks.len())) else { return };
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
        let dir = self.library.borrow().as_ref().and_then(|l| l.find(&r)).unwrap_or_default();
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
        w.set_setup_rows(list(all.iter().enumerate().map(|(i, s)| {
            let files: Vec<String> = [&s.config, &s.cartridge].into_iter().flatten().map(|p| file_name(p)).collect();
            let about = match i { 0 => "A plain C64 with stock settings".into(), 1 => "VICE exactly as you have saved it".into(), _ if files.is_empty() => "A plain C64".into(), _ => files.join(" and ") };
            SetupRow { name: s.name.as_str().into(), about: about.into(), fixed: i < 2 }
        }).collect()));
        w.set_kind_rows(list(Kind::ALL.iter().filter(|k| **k != Kind::Music).map(|k| KindRow { kind: k.label().into(), setup: vice::setup_for(&self.store, "", *k).name.into() }).collect()));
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
    fn choose(&self, folder: bool, then: impl FnOnce(Rc<View>, PathBuf) + 'static) {
        let me = self.me.clone();
        let _ = slint::spawn_local(async move {
            let d = rfd::AsyncFileDialog::new();
            let picked = if folder { d.pick_folder().await } else { d.pick_file().await };
            if let (Some(p), Some(v)) = (picked, me.upgrade()) { then(v, p.path().into()) }
        });
    }
}
