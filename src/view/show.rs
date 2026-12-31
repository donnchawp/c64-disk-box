//! The show: random crack intros, one after another in the same VICE.
use super::*;

/// How long each intro gets, in seconds, unless another time is chosen.
const TIMES: [u64; 4] = [15, 30, 60, 120];
const USUAL: u64 = 30;
/// How many of those just watched are listed.
const WATCHED: usize = 50;
/// VICE may still be starting, so keep asking for this long.
const PATIENCE: Duration = Duration::from_secs(10);

pub(super) struct Show {
    /// Tells answers for this show from those for an earlier one.
    id: u64,
    /// The next one is on its way.
    changing: bool,
    staying: bool,
    /// When this one started, or stopped being kept.
    since: Instant,
    now: Option<Release>,
    shown: HashSet<String>,
    turn: u64,
}

impl View {
    pub(super) fn open_show(&self) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_selected("".into());
        self.window.set_page(Page::Show);
        self.draw_show();
        self.ask_for(Query::Intros)
    }
    pub(super) fn prepare_show_page(&self) {
        self.window.set_show_times(names(TIMES.iter().map(|t| format!("{t} seconds"))));
        self.window.set_show_time(format!("{} seconds", self.show_time()).into());
        self.draw_show()
    }
    fn show_time(&self) -> u64 { self.store.get("settings", "show seconds").unwrap_or(USUAL) }
    pub(super) fn set_show_time(&self, text: &str) {
        let Some(t) = text.split(' ').next().and_then(|t| t.parse::<u64>().ok()) else { return };
        let _ = self.store.put("settings", "show seconds", &t);
        self.tick()
    }

    /// The page and the bar, as things are now.
    pub(super) fn draw_show(&self) {
        let w = &self.window;
        let show = self.show.borrow();
        let now = show.as_ref().and_then(|s| s.now.clone());
        w.set_showing(show.is_some());
        w.set_staying(show.as_ref().is_some_and(|s| s.staying));
        w.set_show_now(now.map(|r| self.tile(&Card { releases: vec![r], ..Default::default() }, Page::Show)).unwrap_or_default());
        drop(show);
        let (all, seen) = (self.intros.get(), self.store.count(intros::SHOWN).min(self.intros.get()));
        let mut says = match all { 0 => "No intros have been found yet.".to_string(), _ => format!("{} from your library. You have seen {}.", plural(all, "intro"), seen) };
        if self.finding.get() { says += " Still looking for more." }
        w.set_show_summary(says.into())
    }

    pub(super) fn play_show(&self) {
        // Whatever is running is closed and saved first.
        self.stop();
        if !self.window.get_status().is_empty() { return }
        if !self.connected() { return self.say("Connect the drive with your Assembly64 library to watch the show.") }
        if self.vice.borrow().is_none() { return self.say("Choose where VICE is in Settings to watch the show.") }
        self.shows.set(self.shows.get() + 1);
        let _ = fs::remove_dir_all(self.place.borrow().vice().join("Show"));
        let shown = self.store.all::<bool>(intros::SHOWN).into_iter().map(|s| s.0).collect();
        *self.show.borrow_mut() = Some(Show { id: self.shows.get(), changing: false, staying: false, since: Instant::now(), now: None, shown, turn: 0 });
        self.window.set_show_left("Choosing an intro…".into());
        self.next_intro();
        self.draw_show()
    }

    /// Chooses and starts another. Asking again while it is on its way does nothing.
    pub(super) fn next_intro(&self) {
        let Some(lib) = self.library.borrow().clone() else { return };
        let (id, shown, last, to) = {
            let mut show = self.show.borrow_mut();
            let Some(s) = show.as_mut().filter(|s| !s.changing) else { return };
            (s.changing, s.staying) = (true, false);
            s.turn += 1;
            // Not the file that VICE has now, nor one that a slow start of an earlier show may still write.
            let to = self.place.borrow().vice().join("Show").join(format!("{}-{}.prg", s.id, s.turn % 2 + 1));
            (s.id, s.shown.clone(), s.now.as_ref().map(|r| r.group.clone()).unwrap_or_default(), to)
        };
        let (index, monitor, asker) = (self.place.borrow().index(), self.vice_monitor(), self.number_opened);
        let mut rng = Rng(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64);
        std::thread::spawn(move || {
            let next = intros::prepare(&index, &lib, &shown, &last, &mut rng, &to).and_then(|n| {
                // The first one starts with VICE itself.
                let asked = Instant::now();
                while monitor.as_ref().is_some_and(|m| m.autostart(&to).is_err()) {
                    if asked.elapsed() > PATIENCE { anyhow::bail!("VICE stopped answering, so the show has ended.") }
                    std::thread::sleep(Duration::from_millis(500))
                }
                Ok(n)
            });
            tell(asker, move |v| v.show_intro(id, next, &to))
        });
    }

    fn show_intro(&self, id: u64, next: Result<(Release, bool)>, program: &Path) {
        // The show may have ended meanwhile.
        if self.show.borrow().as_ref().is_none_or(|s| s.id != id) { return }
        let (r, again) = match next { Ok(n) => n, Err(e) => return self.end_show(&e.to_string()) };
        if self.port.load(Ordering::SeqCst) == 0 {
            let Some(bin) = self.vice.borrow().clone() else { return self.end_show("") };
            let setup = vice::instead(&self.store, Kind::Intro, program);
            let vice = match Vice::start_show(&bin, &setup, program, &self.place.borrow().vice()) { Ok(v) => v, Err(e) => return self.end_show(&e.to_string()) };
            self.port.store(vice.port, Ordering::SeqCst);
            *self.running.borrow_mut() = Some(Running { release: r.clone(), player: Player::Vice(vice), files: vec![program.into()], disks: vec![], index: 0, memory: vec![], started: Instant::now() });
        }
        if again { let _ = self.store.clear(intros::SHOWN); }
        let _ = self.store.put(intros::SHOWN, &r.key, &true);
        if let Some(s) = self.show.borrow_mut().as_mut() {
            if again { s.shown.clear() }
            s.shown.insert(r.key.clone());
            (s.changing, s.since, s.now) = (false, Instant::now(), Some(r.clone()));
        }
        self.remember(std::iter::once(&r));
        self.window.set_status(format!("Intro show: {}", if r.group.is_empty() { &r.name } else { &r.group }).into());
        // Nothing here has disks, files or a setup to change to.
        self.window.set_setup("".into());
        self.window.set_memory(ModelRc::default());
        self.window.set_can_fix(false);
        self.window.set_playing(true);
        self.watched.borrow_mut().insert(0, r);
        self.watched.borrow_mut().truncate(WATCHED);
        self.in_watched.set(self.watched.borrow().iter().map(|r| Shown::Item(Item { release: r.clone(), versions: 1, family: String::new() })).collect());
        self.draw_show();
        self.tick()
    }
    fn end_show(&self, why: &str) { self.stop(); self.say(why) }

    pub(super) fn stay(&self) {
        if let Some(s) = self.show.borrow_mut().as_mut() { (s.staying, s.since) = (!s.staying, Instant::now()) }
        self.draw_show();
        self.tick()
    }

    /// Counts down, and goes on when the time is up.
    pub(super) fn tick(&self) {
        let left = match self.show.borrow().as_ref() {
            Some(s) if s.now.is_some() && !s.changing => if s.staying { None } else { Some(Duration::from_secs(self.show_time()).saturating_sub(s.since.elapsed())) },
            _ => return,
        };
        self.window.set_show_left(match left { None => "Staying on this one".into(), Some(t) => format!("Next one in {}", plural(t.as_secs_f32().ceil() as usize, "second")).into() });
        if left == Some(Duration::ZERO) { self.next_intro() }
    }
}
