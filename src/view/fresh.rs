//! What has been added to Assembly64 since the last update. Its files are fetched when something is run.
use super::*;
use crate::{csdb::now, fresh::{best, is_fresh, shelf, List}};

/// How long the list is good for, in seconds.
const HOUR: u64 = 3600;
/// About a screenful. Choosing a kind looks for this many, and so does asking for more of it.
const SCREEN: usize = 24;

/// Something to run once its files are here.
pub(super) struct Awaited { release: Release, file: Option<PathBuf>, image: Option<PathBuf> }

impl View {
    pub(super) fn open_fresh(&self) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_can_go_back(false);
        self.window.set_selected("".into());
        self.window.set_page(Page::Fresh);
        self.draw_fresh();
        if now().saturating_sub(List::load(&self.store).asked) >= HOUR { self.check_fresh(false) } else { self.look_further() }
    }
    pub(super) fn set_fresh_kind(&self, kind: i32) {
        self.window.set_fresh_kind(kind);
        self.fresh_wanted.set(SCREEN);
        self.draw_fresh();
        self.window.set_fresh_stamp(self.window.get_fresh_stamp() + 1);
        self.look_further()
    }
    pub(super) fn more_fresh(&self) {
        if self.window.get_fresh_busy() { return }
        self.fresh_wanted.set(self.fresh_count.get() + SCREEN);
        self.check_fresh(true)
    }
    /// The newest may have little or none of the kind that was chosen, so this asks for older ones until there are enough.
    fn look_further(&self) {
        let w = &self.window;
        let short = self.in_fresh.more.get() && self.fresh_count.get() < self.fresh_wanted.get();
        if short && w.get_page() == Page::Fresh && Self::kind(w.get_fresh_kind()).is_some() { self.check_fresh(true) }
    }
    /// Asks the server for the top of the list again, or for more of it.
    pub(super) fn check_fresh(&self, more: bool) {
        if self.window.get_fresh_busy() { return }
        self.window.set_fresh_busy(true);
        self.fresh_had.set(if more { List::load(&self.store).items.len() } else { 0 });
        self.fresh_trouble.borrow_mut().clear();
        self.draw_fresh();
        let _ = self.ask.send(Ask::Fresh { more });
    }
    pub(super) fn checked_fresh(&self, result: Result<(), String>) {
        self.window.set_fresh_busy(false);
        *self.fresh_trouble.borrow_mut() = result.err().unwrap_or_default();
        self.draw_fresh();
        // A server that fails, or sends what is already here, isn't asked again and again.
        if self.fresh_trouble.borrow().is_empty() && List::load(&self.store).items.len() > self.fresh_had.get() { self.look_further() }
    }

    pub(super) fn draw_fresh(&self) {
        let w = &self.window;
        let (all, more) = List::load(&self.store).since_update(&self.store);
        let kind = Self::kind(w.get_fresh_kind());
        let total = all.len();
        let mut days: Vec<(String, Vec<Card>)> = vec![];
        let (mut known, mut facts) = (vec![], self.fresh_facts.borrow_mut());
        for i in all {
            let r = i.release();
            facts.insert(r.key.clone(), (i.day(), i.ai));
            known.push(r.clone());
            if kind.is_some_and(|k| k != r.kind) { continue }
            let day = format!("Added {}", shelf::pretty(i.added.get(..10).unwrap_or(&i.added)));
            if days.last().is_none_or(|d| d.0 != day) { days.push((day, vec![])) }
            days.last_mut().unwrap().1.push(Card { releases: vec![r], ..Default::default() });
        }
        drop(facts);
        self.remember(known.iter());
        let count: usize = days.iter().map(|d| d.1.len()).sum();
        self.fresh_count.set(count);
        let since = self.store.versions().first().map_or("in the last month".into(), |v| format!("since your update of {}", shelf::pretty(&v.1)));
        let trouble = self.fresh_trouble.borrow();
        let of = if kind.is_some() { format!("{count} of ") } else { String::new() };
        let newest = if more { format!("{}he newest ", if of.is_empty() { 'T' } else { 't' }) } else { String::new() };
        let says = if total > 0 { format!("{of}{newest}{total} added to Assembly64 {since}.") }
            else if w.get_fresh_busy() { "Asking Assembly64…".into() }
            else if !trouble.is_empty() { String::new() }
            else { format!("Nothing has been added to Assembly64 {since}.") };
        let why = if trouble.is_empty() { String::new() } else { format!("Couldn't check for more: {trouble}.") };
        let further = if kind.is_some() && more && total > 0 && w.get_fresh_busy() { "Looking further back…".into() } else { String::new() };
        w.set_fresh_summary([says, further, why].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").into());
        self.in_fresh.more.set(more);
        self.in_fresh.set(days, self.columns())
    }

    /// Where a release's files are: the library, or what was fetched.
    pub(super) fn library_of(&self, r: &Release) -> Option<Library> {
        if is_fresh(r) { Some(shelf(&self.place.borrow().downloads())) } else { self.library.borrow().clone() }
    }
    pub(super) fn best_of(&self, r: &Release) -> Release { best(&self.store, self.library.borrow().as_ref(), r) }
    pub(super) fn awaits(&self, key: &str) -> bool { self.awaited.borrow().as_ref().is_some_and(|a| a.release.key == key) }
    pub(super) fn must_fetch(&self, r: &Release) -> bool { is_fresh(r) && self.library_of(r).is_some_and(|l| l.files(r).is_empty()) }

    /// Gets its files, and runs it once they are here.
    pub(super) fn fetch(&self, release: Release, file: Option<PathBuf>, image: Option<PathBuf>) {
        self.say(&format!("Getting {}…", release.name));
        self.window.set_fetching(true);
        let _ = self.ask.send(Ask::Fetch(release.clone()));
        *self.awaited.borrow_mut() = Some(Awaited { release, file, image })
    }
    pub(super) fn stop_fetching(&self) {
        self.window.set_fetching(false);
        if self.awaited.borrow_mut().take().is_some() { let _ = self.ask.send(Ask::Forget); }
    }
    pub(super) fn still_fetching(&self, key: &str, at: usize, of: usize) {
        let awaited = self.awaited.borrow();
        let Some(a) = awaited.as_ref().filter(|a| a.release.key == key && of > 1) else { return };
        self.window.set_status(format!("Getting {}… {at} of {of}", a.release.name).into())
    }
    pub(super) fn fetched(&self, key: &str, result: Result<(), String>) {
        let Some(a) = self.awaited.borrow_mut().take_if(|a| a.release.key == key) else { return };
        self.window.set_fetching(false);
        let result = result.and_then(|_| if self.must_fetch(&self.best_of(&a.release)) { Err("it has nothing that can be run".into()) } else { Ok(()) });
        match result {
            Ok(()) => self.run_with(key, a.file, a.image),
            Err(e) => self.say(&format!("Couldn't get {}: {e}.", a.release.name)),
        }
    }
}
