//! The best rated on CSDb.
use super::*;
use crate::{charts::{Chart, Listed, DAY}, csdb::now, fresh::is_fresh};

/// How long to leave a chart that couldn't be had, unless somebody asks.
const AGAIN: Duration = Duration::from_secs(3600);

impl View {
    fn chart(&self) -> Chart { Chart::ALL.get(self.window.get_chart() as usize).copied().unwrap_or(Chart::Demos) }

    pub(super) fn open_charts(&self) {
        self.back.borrow_mut().clear();
        *self.before.borrow_mut() = None;
        *self.looking.borrow_mut() = None;
        self.window.set_can_go_back(false);
        self.window.set_selected("".into());
        self.window.set_page(Page::Charts);
        self.look_at_chart()
    }
    pub(super) fn set_chart(&self, n: i32) {
        self.window.set_chart(n);
        self.window.set_chart_stamp(self.window.get_chart_stamp() + 1);
        self.look_at_chart()
    }
    fn look_at_chart(&self) {
        let c = self.chart();
        // One that failed isn't asked for at every visit.
        let failed = self.chart_trouble.borrow().get(c.name()).is_some_and(|t| t.1.elapsed() < AGAIN);
        if !failed && now().saturating_sub(Listed::load(&self.store, c).asked) >= DAY { self.check_chart() }
        self.draw_chart()
    }
    pub(super) fn check_chart(&self) {
        let c = self.chart();
        if self.charting.borrow().contains(&c) { return }
        self.charting.borrow_mut().push(c);
        self.chart_trouble.borrow_mut().remove(c.name());
        self.draw_chart();
        let _ = self.ask.send(Ask::Chart(c));
    }
    pub(super) fn checked_chart(&self, c: Chart, result: Option<Result<(), String>>) {
        if result.is_some() { self.charting.borrow_mut().retain(|x| *x != c) }
        if let Some(Err(e)) = result { self.chart_trouble.borrow_mut().insert(c.name(), (e, Instant::now())); }
        self.numbers.borrow_mut().extend(numbers(&self.store));
        if c == self.chart() { self.draw_chart() }
    }
    /// The library has been read again, so more of them may be in it.
    pub(super) fn find_charts_again(&self) { let _ = self.ask.send(Ask::FindCharts); }

    /// A chart doesn't say who made it, but the list of what was just released may have.
    fn known_better(&self, r: Release) -> Release { self.known.borrow().get(&r.key).filter(|k| is_fresh(&r) && is_fresh(k)).cloned().unwrap_or(r) }

    pub(super) fn draw_chart(&self) {
        let (w, c) = (&self.window, self.chart());
        let list = Listed::load(&self.store, c);
        let cards: Vec<Card> = list.places.iter().filter_map(|p| Some(Card { releases: vec![self.known_better(p.to_run()?)], place: p.place, score: p.score, ..Default::default() })).collect();
        self.remember(cards.iter().flat_map(|c| &c.releases));
        let (busy, trouble) = (self.charting.borrow().contains(&c), self.chart_trouble.borrow());
        let why = trouble.get(c.name()).map(|t| format!(" Couldn't get the latest: {}.", t.0)).unwrap_or_default();
        let says = if cards.is_empty() { if busy { "Asking Assembly64…".into() } else { String::new() } }
            else if list.asked == 0 { "The best rated on CSDb, as of your last Assembly64 update.".into() }
            else { format!("The best rated on CSDb, from Assembly64. Checked {}.", match day_of(list.asked) { d if d == today() => "today".into(), d => format!("on {}", shelf::pretty(&d)) }) };
        w.set_chart_summary(format!("{says}{why}").trim().into());
        w.set_chart_busy(busy);
        self.in_charts.set(vec![(String::new(), cards)], self.columns())
    }
}
fn day_of(seconds: u64) -> String { day(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)) }
