//! Pages about games, from what GameBase64 says, and its pictures elsewhere.
use super::{ui::{Choice, GameInfo, Maker, Near}, *};
use crate::{gamebase::{self, GamePage, Look}, indexer::{AskGame, Candidate, Glance, PageOf}, matching::{Chosen, Matched, GAMEBASE}};
use std::sync::mpsc::Receiver;

/// How large a picture is shown before it is clicked, and after.
const SMALL: u32 = 480;
/// Covers in a list are smaller still, as there can be hundreds.
const BESIDE: u32 = 240;
const LARGE: u32 = 2400;
/// Versions listed on the page before the rest are asked for.
const LISTED: usize = 40;
/// Choices a person made, by release.
const CHOSEN: &str = "game of";
/// Starts the key of a result that is one of GameBase's games, by its number.
const MADE: &str = "made:";

/// A picture to read. Those for a page that has been left are skipped, and 0 is for no page.
pub(super) struct Wanted { file: PathBuf, most: u32, page: u64 }
/// A picture's label and file, and the small one if it has been read.
type Seen = (String, PathBuf, Option<Image>);
/// Which reading of GameBase said so, the game, and what to show with it.
type Known = (u64, Option<Matched>, Rc<Glance>);
type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// What is open on the game page.
pub(super) struct Open {
    /// The version that was clicked, unless that was a row for several.
    from: Option<Release>,
    /// What to put in a tile's place if none of the choices is right.
    key: String,
    asking: Asking,
    page: GamePage,
    choices: Vec<Candidate>,
    /// The pictures that can be looked at, screenshots first.
    scans: RefCell<Vec<Seen>>,
    /// How far down it was when it was left.
    pub(super) scroll: Cell<f32>,
}
#[derive(Clone, Copy, PartialEq)]
enum Asking { No, /** The answer is worth remembering. */ Once, Always }

#[derive(Default)]
pub(super) struct Games {
    dir: RefCell<Option<PathBuf>>,
    /// What each tile is, and which reading of GameBase said so.
    matched: RefCell<HashMap<String, Known>>,
    reading: Cell<u64>,
    waiting: RefCell<HashSet<String>>,
    asked: RefCell<Vec<AskGame>>,
    /// The page that has been asked for.
    wanted: RefCell<Option<(PageOf, Option<Release>, String)>>,
    /// Where it was asked for.
    wanted_from: Cell<Option<Page>>,
    pub(super) open: RefCell<Option<Rc<Open>>>,
    pictures: RefCell<Option<Sender<Wanted>>>,
    /// Goes up with every page, so pictures for an earlier one are skipped.
    page: Arc<AtomicU64>,
    tried: RefCell<HashMap<PathBuf, Instant>>,
    large: Cell<usize>,
    /// The pictures that Next goes through.
    viewing: RefCell<Vec<Seen>>,
    /// Pictures have been read since the lists were drawn.
    new_pictures: Cell<bool>,
    /// The files that are the game whose versions are listed on a page of their own.
    listed: RefCell<Vec<String>>,
}

/// Reads pictures from what may be a slow drive.
pub(super) fn read_pictures(wanted: Receiver<Wanted>, page: Arc<AtomicU64>, window: u64) {
    let mut waiting: Vec<Wanted> = vec![];
    loop {
        if waiting.is_empty() { match wanted.recv() { Ok(w) => waiting.push(w), Err(_) => return } }
        waiting.extend(wanted.try_iter());
        // A page's pictures come in order. In a list, the last asked for are the ones on screen.
        let next = waiting.iter().position(|w| w.page != 0).unwrap_or(waiting.len() - 1);
        let w = waiting.remove(next);
        if w.page != 0 && w.page != page.load(Ordering::SeqCst) { continue }
        let pixels = load(&w.file, w.most);
        tell(window, move |v| v.picture_read(w, pixels))
    }
}
fn load(file: &Path, most: u32) -> Option<Pixels> {
    let mut r = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(20_000), Some(20_000), Some(512 << 20));
    r.limits(limits);
    let i = r.decode().ok()?;
    let i = if i.width() > most || i.height() > most { i.thumbnail(most, most) } else { i }.to_rgba8();
    Some(Pixels::clone_from_slice(i.as_raw(), i.width(), i.height()))
}

fn is_gamebase(r: &Release) -> bool { r.entries.iter().any(|e| e.collection == GAMEBASE) }

/// What to call a version in the list. Only cracks have a group to tell them apart.
fn whose(r: &Release) -> &'static str {
    if is_gamebase(r) { "GameBase64" } else if r.entries.iter().any(|e| e.collection == "OneLoad64") { "OneLoad64" } else { r.kind.label() }
}

/// A result found by its maker is one game, whatever else has its name.
pub(super) fn known_as(key: &str, game: Option<u32>) -> String { game.map_or_else(|| key.into(), |id| format!("{MADE}{id}")) }

impl View {
    pub(super) fn prepare_games(&self) {
        let (send, get) = channel();
        *self.games.pictures.borrow_mut() = Some(send);
        // 0 is for lists.
        self.games.page.store(1, Ordering::SeqCst);
        let (page, window) = (self.games.page.clone(), self.number_opened);
        std::thread::spawn(move || read_pictures(get, page, window));
        *self.games.dir.borrow_mut() = self.store.get("settings", "gamebase");
        self.say_gamebase(false)
    }

    pub(super) fn uses_gamebase(&self) -> bool { self.games.dir.borrow().is_some() }
    /// The game page that is open, noting how far down it is.
    pub(super) fn game_here(&self) -> Option<Rc<Open>> {
        let open = self.games.open.borrow().clone().filter(|_| self.window.get_page() == Page::Game)?;
        open.scroll.set(self.window.get_game_scroll());
        Some(open)
    }

    // Settings

    /// Uses the GameBase in this folder, if there is one.
    pub fn use_gamebase(&self, dir: &Path) {
        if let Err(e) = gamebase::check(dir) { return self.window.set_gamebase_note(e.to_string().into()) }
        if self.store.put("settings", "gamebase", &dir).is_err() { return self.window.set_gamebase_note("That couldn't be saved.".into()) }
        *self.games.dir.borrow_mut() = Some(dir.into());
        self.say_gamebase(true);
        let _ = self.reader.send(Tell::Look);
    }
    pub(super) fn remove_gamebase(&self) {
        let _ = self.store.remove("settings", "gamebase");
        *self.games.dir.borrow_mut() = None;
        self.forget_page();
        self.games.matched.borrow_mut().clear();
        self.games.waiting.borrow_mut().clear();
        self.say_gamebase(false);
        self.redraw(|_| true);
        let _ = self.reader.send(Tell::Look);
        self.search_again()
    }
    fn say_gamebase(&self, reading: bool) {
        let (w, dir) = (&self.window, self.games.dir.borrow());
        w.set_gamebase_used(dir.is_some());
        w.set_gamebase_place(dir.as_ref().map_or("Not used".into(), |d| d.display().to_string()).into());
        // Anything else about it is said by the reader, as its drive may be slow to answer.
        w.set_gamebase_note(if reading { "Reading GameBase and matching it to your games…" } else { "" }.into())
    }
    /// GameBase is being read, or has been.
    pub(super) fn gamebase_read(&self, reading: bool, changed: bool, note: Option<String>) {
        self.say_gamebase(reading);
        if let Some(n) = note.filter(|_| self.uses_gamebase()) { self.window.set_gamebase_note(n.into()) }
        if !changed { return }
        self.look_at_games_again();
        self.search_again()
    }
    /// The library or GameBase has changed, so every tile asks again. What it was stays until then.
    pub(super) fn look_at_games_again(&self) {
        if self.games.dir.borrow().is_none() { return }
        self.games.reading.set(self.games.reading.get() + 1);
        self.games.waiting.borrow_mut().clear();
        self.games.tried.borrow_mut().clear();
        self.redraw(|_| true)
    }

    // Tiles

    /// Which game a tile is, asking if that isn't known. `every` is for one that stands for several versions.
    pub(super) fn match_of(&self, key: &str, r: &Release, every: bool, game: Option<u32>, ask: bool) -> Option<Matched> {
        if r.kind != Kind::Game || self.games.dir.borrow().is_none() { return None }
        let named = known_as(key, game);
        let key = named.as_str();
        let known = self.games.matched.borrow().get(key).cloned();
        let now = self.games.reading.get();
        if ask && known.as_ref().is_none_or(|k| k.0 != now) && self.games.waiting.borrow_mut().insert(key.into()) {
            self.games.asked.borrow_mut().push(AskGame { tile: key.into(), release: r.clone(), every, game, chosen: if every { None } else { self.store.get(CHOSEN, &r.key) }, reading: now })
        }
        known?.1
    }
    pub(super) fn ask_about_games(&self) {
        let all = self.games.asked.take();
        if !all.is_empty() { if let Some(dir) = self.games.dir.borrow().clone() { let _ = self.search.send(Search::Games { dir, asked: all }); } }
    }
    pub(super) fn games_matched(&self, all: Vec<(AskGame, Option<Matched>, Glance)>) {
        let mut keys = HashSet::new();
        for (a, m, g) in all {
            if a.reading != self.games.reading.get() || !self.games.waiting.borrow_mut().remove(&a.tile) { continue }
            let old = self.games.matched.borrow_mut().insert(a.tile, (a.reading, m.clone(), Rc::new(g.clone())));
            // A row that was waiting may be shorter now that there is nothing to show.
            if old.is_none_or(|o| o.1 != m || *o.2 != g) { keys.insert(a.release.key); }
        }
        if !keys.is_empty() { self.redraw(|r| keys.contains(&r.key)) }
    }
    /// GameBase's screenshot of a game that has no other picture.
    pub(super) fn far_picture(&self, m: &Matched) -> Option<Image> {
        let Matched::One { shot, .. } = m else { return None };
        self.far(self.games.dir.borrow().as_ref()?.join("Screenshots").join(gamebase::inside(shot)?), SMALL)
    }
    /// A picture on GameBase's drive, if it has been read. If not, it is asked for.
    fn far(&self, file: PathBuf, most: u32) -> Option<Image> {
        let now = self.now();
        if let Some(p) = self.pictures.borrow_mut().get_mut(&*file.to_string_lossy()) { p.1 = now; return Some(p.0.clone()) }
        let mut tried = self.games.tried.borrow_mut();
        if tried.get(&file).is_none_or(|t| t.elapsed() > ASK_AGAIN) {
            tried.insert(file.clone(), Instant::now());
            self.read_picture(Wanted { file, most, page: 0 })
        }
        None
    }
    /// What goes beside a result's name.
    pub(super) fn beside(&self, key: &str, game: Option<u32>, r: &Release, has_image: bool) -> Line {
        if r.kind != Kind::Game || !self.uses_gamebase() { return Line { big: has_image, ..Default::default() } }
        // Until the answer comes there is room for a picture, so the list doesn't jump.
        let Some((_, m, g)) = self.games.matched.borrow().get(&known_as(key, game)).cloned() else { return Line { big: true, ..Default::default() } };
        let covers = g.covers.iter().enumerate().filter_map(|(at, (label, file))| Some(Scan { label: label.as_str().into(), image: self.far(file.clone(), BESIDE)?, ready: true, at: at as i32 })).collect();
        let games = g.games.iter().map(|c| {
            let image = c.shot.clone().and_then(|s| self.far(s, SMALL));
            Choice { id: c.id as i32, name: c.name.as_str().into(), about: c.about.as_str().into(), ready: image.is_some(), image: image.unwrap_or_default() }
        }).collect();
        Line { big: has_image || m.is_some(), about: g.about.as_str().into(), covers: list(covers), games: list(games), more_games: g.more as i32, ..Default::default() }
    }
    /// Pictures come one at a time, so the lists are drawn again for several together.
    pub(super) fn show_new_pictures(&self) { if self.games.new_pictures.take() { self.redraw(|r| r.kind == Kind::Game) } }
    fn read_picture(&self, w: Wanted) { if let Some(p) = self.games.pictures.borrow().as_ref() { let _ = p.send(w); } }
    fn picture_read(&self, w: Wanted, pixels: Option<Pixels>) {
        let picture = pixels.map(Image::from_rgba8);
        if w.page == 0 {
            let Some(i) = picture else { return };
            let now = self.now();
            self.hold(&w.file.to_string_lossy(), i, now);
            self.games.tried.borrow_mut().remove(&w.file);
            return self.games.new_pictures.set(true)
        }
        if w.most == LARGE {
            let label = self.games.viewing.borrow().get(self.games.large.get()).filter(|s| s.1 == w.file).map(|s| s.0.clone());
            if let (Some(l), Some(i), true) = (label, picture, self.window.get_looking()) { self.window.set_large(Scan { label: l.into(), image: i, ready: true, at: 0 }) }
            return
        }
        let Some(open) = self.games.open.borrow().clone().filter(|_| w.page == self.games.page.load(Ordering::SeqCst)) else { return };
        {
            let mut all = open.scans.borrow_mut();
            // One that can't be read is left out.
            match picture { Some(i) => for s in all.iter_mut().filter(|s| s.1 == w.file) { s.2 = Some(i.clone()) }, None => all.retain(|s| s.1 != w.file) }
        }
        self.draw_scans(&open)
    }

    // The page

    /// The release behind a tile, and whether the tile stands for several.
    fn behind(&self, key: &str) -> Option<(Release, bool)> {
        if let Some(m) = self.made_here(key) { return Some((m.item.release, m.item.versions > 1)) }
        if key.starts_with(FAMILY) {
            let group = self.in_group.borrow();
            let all = [&self.in_found, &group.lines, &self.in_watched];
            return all.iter().find_map(|l| l.lines.borrow().iter().find_map(|s| match s { Shown::Item(i) | Shown::Made(Made { item: i, .. }) if key[FAMILY.len()..] == i.family => Some(i.release.clone()), _ => None })).map(|r| (r, true))
        }
        let known = self.known.borrow();
        Some((known.get(key.strip_prefix(VERSIONS).unwrap_or(key))?.clone(), key.starts_with(VERSIONS)))
    }
    /// Runs a result found by who made it: that game's own file, or its page if there are several versions.
    pub(super) fn run_made(&self, key: &str) -> bool {
        let Some(m) = self.made_here(key) else { return false };
        if m.item.versions > 1 { self.open_game(key) } else { let r = &m.item.release.key; self.run(r, self.file_among(r, &m.files)) }
        true
    }
    pub(super) fn open_game(&self, key: &str) {
        let Some((r, every)) = self.behind(key) else { return };
        if let Some(m) = self.made_here(key) { return self.ask_for_page(PageOf::Game(m.game), (!every).then_some(r), key) }
        match self.games.matched.borrow().get(key).and_then(|m| m.1.clone()) {
            Some(Matched::One { id, .. }) => self.ask_for_page(PageOf::Game(id), (!every).then_some(r), key),
            Some(Matched::Several { .. }) => self.ask_for_page(PageOf::Several { release: Box::new(r.clone()), every }, (!every).then_some(r), key),
            None => {}
        }
    }
    /// A result that was found by who made it.
    pub(super) fn made_here(&self, key: &str) -> Option<Made> {
        let id: u32 = key.strip_prefix(MADE)?.parse().ok()?;
        // A disk has one version of it, whatever else there is.
        if self.window.get_page() == Page::Mixed {
            let picks = self.picks.borrow();
            let c = picks.iter().find(|c| c.game == Some(id))?;
            return Some(Made { item: Item { release: c.releases.first()?.clone(), versions: 1, family: String::new() }, why: String::new(), game: id, files: c.files.clone() })
        }
        let group = self.in_group.borrow();
        let list = match self.window.get_page() { Page::Found => &self.in_found, Page::Group => &group.lines, _ => return None };
        let lines = list.lines.borrow();
        lines.iter().find_map(|s| match s { Shown::Made(m) if m.game == id => Some(m.clone()), _ => None })
    }
    /// Whether a click on a tile for several versions should open a page.
    pub(super) fn has_page(&self, key: &str) -> bool { self.games.dir.borrow().is_some() && self.games.matched.borrow().get(key).is_some_and(|m| m.1.is_some()) }
    /// Whatever page was on its way isn't wanted now.
    pub(super) fn forget_page(&self) { *self.games.wanted.borrow_mut() = None }
    fn ask_for_page(&self, of: PageOf, from: Option<Release>, key: &str) {
        let Some(dir) = self.games.dir.borrow().clone() else { return };
        *self.games.wanted.borrow_mut() = Some((of.clone(), from, key.into()));
        self.games.wanted_from.set(Some(self.window.get_page()));
        let _ = self.search.send(Search::Page { dir, of });
    }
    pub(super) fn page_found(&self, of: PageOf, page: Option<Box<GamePage>>, choices: Vec<Candidate>, sure: bool) {
        if self.games.wanted.borrow().as_ref().is_none_or(|w| w.0 != of) { return }
        let Some((_, from, key)) = self.games.wanted.take() else { return };
        // Something else has been opened since, or GameBase has been removed.
        if self.games.wanted_from.get() != Some(self.window.get_page()) || !self.uses_gamebase() { return }
        if page.is_none() && choices.is_empty() { return self.say("GameBase is still being read. Try again in a moment.") }
        let every = from.is_none();
        let page = page.map(|p| *p).unwrap_or_default();
        self.remember(page.versions.iter());
        let asking = if choices.is_empty() { Asking::No } else if every || sure { Asking::Always } else { Asking::Once };
        let scans = page.shots.iter().map(|p| (String::new(), p.clone(), None)).chain(page.extras.iter().filter_map(|e| match &e.look { Look::Picture(p) => Some((e.name.clone(), p.clone(), None)), _ => None })).chain(choices.iter().filter_map(|c| Some((String::new(), c.shot.clone()?, None)))).collect();
        let new = Rc::new(Open { from, key, asking, page, choices, scans: RefCell::new(scans), scroll: Cell::new(0.0) });
        // The question goes once it has been answered. Anything else can be gone back to.
        if self.window.get_page() == Page::Game {
            let answered = self.games.open.borrow().as_ref().is_some_and(|o| o.asking != Asking::No);
            if !answered { self.back.borrow_mut().push(self.here()) }
        } else { self.go(Page::Game) }
        self.show_game(new)
    }
    pub(super) fn show_game(&self, open: Rc<Open>) {
        let page = self.games.page.fetch_add(1, Ordering::SeqCst) + 1;
        self.window.set_looking(false);
        self.window.set_game_scroll(open.scroll.get());
        for s in open.scans.borrow().iter().filter(|s| s.2.is_none()) { self.read_picture(Wanted { file: s.1.clone(), most: SMALL, page }) }
        *self.games.open.borrow_mut() = Some(open);
        self.draw_game()
    }
    /// The version that Run and the star are for.
    fn main_version(&self, o: &Open) -> Option<Release> {
        if let Some(r) = &o.from { return Some(r.clone()) }
        let has_files = |r: &&Release| self.store.get::<bool>("empty", &r.key) != Some(true);
        o.page.versions.iter().find(has_files).or(o.page.versions.first()).cloned()
    }
    pub(super) fn draw_game(&self) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        let (w, g) = (&self.window, &o.page.game);
        w.set_game_asking(o.asking != Asking::No);
        if o.asking != Asking::No {
            w.set_game(GameInfo { name: o.choices.first().map(|c| c.name.as_str()).unwrap_or_default().into(), ..Default::default() });
            return self.draw_choices(&o)
        }
        let main = self.main_version(&o);
        let year = if g.year > 0 { g.year.to_string() } else { String::new() };
        let said = |all: &[&str], between: &str| all.iter().copied().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(between);
        let rest = o.page.versions.len().saturating_sub(LISTED);
        w.set_game(GameInfo {
            key: main.as_ref().map(|r| r.key.as_str()).unwrap_or_default().into(), starred: main.is_some_and(|r| self.starred.borrow().contains(&r.key)),
            name: g.name.as_str().into(), publisher: g.publisher.as_str().into(), about: said(&[&year, &g.genre, &g.players, &g.control], ", ").into(),
            notes: g.notes.as_str().into(), language: g.language.as_str().into(), own: said(&[&g.video, &g.version], ", ").into(), unplugged: !o.page.connected,
            can_change: o.from.as_ref().is_some_and(|r| !is_gamebase(r)),
            more: if rest > 0 { format!("All {} versions", o.page.versions.len()) } else { String::new() }.into(),
        });
        w.set_game_papers(names(self.papers(&o).iter().map(|e| &e.name)));
        let mut makers = vec![];
        for (role, who) in [("Code", &g.programmer), ("Graphics", &g.artist), ("Music", &g.musician)] {
            for (n, p) in gamebase::people(who).into_iter().enumerate() { makers.push(Maker { role: if n == 0 { role } else { "" }.into(), name: p.into() }) }
        }
        w.set_game_makers(list(makers));
        w.set_game_near(list(o.page.near.iter().map(|(id, name)| Near { id: *id as i32, name: name.as_str().into() }).collect()));
        self.in_game.set(o.page.versions.iter().take(LISTED).map(|r| Shown::Version(Item { release: r.clone(), versions: 1, family: String::new() }, whose(r))).collect());
        self.draw_scans(&o)
    }
    fn draw_scans(&self, o: &Open) {
        if o.asking != Asking::No { return self.draw_choices(o) }
        let (shots, extras): (Vec<_>, Vec<_>) = o.scans.borrow().iter().map(|(l, _, i)| Scan { label: l.as_str().into(), ready: i.is_some(), image: i.clone().unwrap_or_default(), at: 0 }).partition(|s| s.label.is_empty());
        self.window.set_game_shots(list(shots));
        self.window.set_game_extras(list(extras))
    }
    fn draw_choices(&self, o: &Open) {
        self.window.set_game_choices(list(o.choices.iter().map(|c| {
            let image = c.shot.as_ref().and_then(|s| o.scans.borrow().iter().find(|x| x.1 == *s)?.2.clone());
            Choice { id: c.id as i32, name: c.name.as_str().into(), about: c.about.as_str().into(), ready: image.is_some(), image: image.unwrap_or_default() }
        }).collect()))
    }
    fn papers(&self, o: &Open) -> Vec<gamebase::Extra> { o.page.extras.iter().filter(|e| !matches!(e.look, Look::Picture(_))).cloned().collect() }

    /// The file that is this game, when GameBase's folder has several games in it.
    pub(super) fn game_file(&self, key: &str) -> Option<PathBuf> {
        let own = match self.window.get_page() {
            Page::Game => self.games.open.borrow().as_ref()?.page.files.clone(),
            Page::Versions => self.games.listed.borrow().clone(),
            _ => return None,
        };
        self.file_among(key, &own)
    }
    /// A release's file that has one of these names, if it is in GameBase's folder.
    fn file_among(&self, key: &str, own: &[String]) -> Option<PathBuf> {
        let r = self.known.borrow().get(key).filter(|r| is_gamebase(r)).cloned()?;
        let files = self.library.borrow().as_ref()?.files(&r);
        files.into_iter().find(|f| f.file_name().is_some_and(|n| own.iter().any(|x| n.to_string_lossy() == **x)))
    }
    pub(super) fn run_game(&self) {
        let main = self.games.open.borrow().as_ref().and_then(|o| self.main_version(o));
        if let Some(r) = main { self.run(&r.key, self.game_file(&r.key)) }
    }
    fn remember_game(&self, r: &Release, c: Chosen, tile: &str) -> bool {
        if self.store.put(CHOSEN, &r.key, &c).is_err() { self.say("That couldn't be saved."); return false }
        for k in [tile, r.key.as_str()] {
            self.games.matched.borrow_mut().remove(k);
            self.games.waiting.borrow_mut().remove(k);
        }
        true
    }
    /// Opens one of the games that a result could be. For a single release that answers which it is.
    pub(super) fn open_one(&self, key: &str, id: i32) {
        let Some((r, every)) = self.behind(key) else { return };
        let known = self.games.matched.borrow().get(key).cloned();
        let Some((_, Some(Matched::Several { sure, .. }), g)) = known else { return };
        let Some(c) = g.games.iter().find(|c| c.id == id as u32) else { return };
        if !every && !sure && !self.remember_game(&r, Chosen { id: c.id, name: c.name.clone() }, key) { return }
        self.ask_for_page(PageOf::Game(c.id), (!every).then_some(r), key)
    }
    /// Says which game a release is, where 0 is none of them.
    pub(super) fn choose_game(&self, id: i32) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        let id = id as u32;
        if let (Asking::Once, Some(r)) = (o.asking, &o.from) {
            let name = o.choices.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
            if !self.remember_game(r, Chosen { id, name }, &o.key) { return }
        }
        if id > 0 { return self.ask_for_page(PageOf::Game(id), o.from.clone(), &o.key) }
        // The page it was called by mistake isn't worth going back to.
        while self.window.get_page() == Page::Game && !self.back.borrow().is_empty() { self.go_back() }
        if o.from.is_none() { self.list_versions(&o.key) }
    }
    pub(super) fn not_this_game(&self) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        let Some(r) = o.from.clone() else { return };
        self.ask_for_page(PageOf::Several { release: Box::new(r.clone()), every: false }, Some(r), &o.key)
    }
    pub(super) fn open_near(&self, id: i32) { self.ask_for_page(PageOf::Game(id as u32), None, "") }
    /// The versions listed are no longer those of one of GameBase's games.
    pub(super) fn forget_listed(&self) { self.games.listed.borrow_mut().clear() }
    pub(super) fn all_game_versions(&self) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        *self.games.listed.borrow_mut() = o.page.files.clone();
        self.window.set_versions_heading(format!("Versions of {}", o.page.game.name).into());
        self.versions.set(vec![(String::new(), o.page.versions.iter().map(|r| Card { releases: vec![r.clone()], ..Default::default() }).collect())], self.columns());
        self.go(Page::Versions)
    }
    pub(super) fn find_maker(&self, name: &str) {
        let q = Query::Maker(name.into());
        self.show_group_page(name);
        self.window.set_group_only_games(true);
        *self.group.borrow_mut() = Some(q.clone());
        self.in_group.borrow().fresh.set(true);
        self.ask_for(q)
    }

    pub(super) fn open_paper(&self, i: i32) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        match self.papers(&o).get(i as usize).map(|e| e.look.clone()) {
            Some(Look::Link(l)) => self.open_page(&l),
            // The drive may take its time.
            Some(Look::Document(p)) => {
                let window = self.number_opened;
                std::thread::spawn(move || if !p.is_file() || open::that_detached(&p).is_err() { tell(window, move |v| v.say(&format!("Couldn't open {}.", file_name(&p)))) });
            }
            _ => {}
        }
    }
    /// Shows one of the page's pictures large.
    pub(super) fn look_at(&self, i: usize) {
        let Some(o) = self.games.open.borrow().clone() else { return };
        let all = o.scans.borrow().clone();
        self.view_large(all, i)
    }
    /// Shows one of a result's covers large.
    pub(super) fn look_at_cover(&self, key: &str, i: usize) {
        let glance = self.games.matched.borrow().get(key).map(|m| m.2.clone());
        let Some(g) = glance else { return };
        // More may have been read since the row was drawn, so go by the cover's own number.
        let Some(clicked) = g.covers.get(i).map(|c| c.1.clone()) else { return };
        let all: Vec<Seen> = g.covers.iter().filter_map(|(label, file)| Some((label.clone(), file.clone(), Some(self.far(file.clone(), BESIDE)?)))).collect();
        if let Some(n) = all.iter().position(|s| s.1 == clicked) { self.view_large(all, n) }
    }
    fn view_large(&self, all: Vec<Seen>, i: usize) {
        self.window.set_looking_among(all.len() as i32);
        *self.games.viewing.borrow_mut() = all;
        self.enlarge(i)
    }
    /// The small one stands in until the large one has been read.
    fn enlarge(&self, i: usize) {
        let Some((label, file, small)) = self.games.viewing.borrow().get(i).cloned() else { return };
        self.games.large.set(i);
        self.window.set_large(Scan { label: label.into(), ready: small.is_some(), image: small.unwrap_or_default(), at: 0 });
        self.window.set_looking(true);
        self.read_picture(Wanted { file, most: LARGE, page: self.games.page.load(Ordering::SeqCst) })
    }
    pub(super) fn step_look(&self, by: i32) {
        let n = self.games.viewing.borrow().len();
        if n > 0 { self.enlarge((self.games.large.get() as i32 + by).rem_euclid(n as i32) as usize) }
    }
}
