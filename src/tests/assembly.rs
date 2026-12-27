use super::entry;
use crate::{assembly::Assembly, csdb::{set_contact, Blocked, Fetch}, model::{merge, Release}, store::Store};
use anyhow::{bail, Result};
use std::{cell::RefCell, time::Duration};

/// Assembly64's server, answering from a list of (number, name, group shown, other group, year, category).
type Row = (u32, &'static str, &'static str, &'static str, i32, u32);
#[derive(Default)]
struct Server { rows: Vec<Row>, trouble: &'static str, asked: RefCell<Vec<String>> }
impl Fetch for Server {
    fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { panic!("CSDb wasn't meant to be asked") }
    fn assembly(&self, url: &str) -> Result<Vec<u8>> {
        self.asked.borrow_mut().push(url.into());
        match self.trouble { "" => {} "stop" => return Err(Blocked.into()), t => bail!(t) }
        let q = url.split("query=").nth(1).unwrap().replace("%22", "\"").replace("%20", " ").replace("%2B", "+").to_lowercase();
        let part = |of: &str| q.split_once(&format!("{of}:\"")).map(|(_, r)| r.split('"').next().unwrap().to_string());
        let (name, group) = (part("name").unwrap(), part("group"));
        // It finds what a name contains, and every group, but only says what the first group is.
        let hits: Vec<_> = self.rows.iter().filter(|r| r.1.to_lowercase().contains(&name) && group.as_ref().is_none_or(|g| [r.2, r.3].iter().any(|x| x.to_lowercase().contains(g)))).take(50)
            .map(|r| serde_json::json!({ "id": r.0.to_string(), "name": r.1, "group": r.2, "year": r.4, "category": r.5 })).collect();
        Ok(serde_json::to_vec(&hits)?)
    }
}
const GAME: u32 = 0;
const DEMO: u32 = 1;

struct World { _dir: tempfile::TempDir, store: Store, server: Server, app: Assembly }
fn world(rows: Vec<Row>) -> World {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("t.db")).unwrap();
    set_contact(&store, "me@example.org").unwrap();
    World { _dir: dir, store, server: Server { rows, ..Default::default() }, app: Assembly::new(Duration::ZERO) }
}
impl World {
    fn number(&mut self, r: &Release) -> Option<u32> { self.app.number(&self.store, &self.server, r) }
    fn asked(&self) -> usize { self.server.asked.borrow().len() }
}
fn release(collection: &str, name: &str, group: &str, year: i32) -> Release {
    let mut e = entry(collection, &format!("{name}/{group}"), 1, name, group, year);
    e.id = None;
    merge(vec![e]).remove(0)
}
fn game(name: &str, group: &str, year: i32) -> Release { release("CSDB-games", name, group, year) }

#[test]
fn the_release_with_the_same_name_kind_group_and_year_is_the_one() {
    let there = || world(vec![(1, "Commando", "Rebels", "", 1985, GAME), (2, "Commando", "Triad", "", 1985, DEMO), (3, "Commando", "Triad", "", 1991, GAME), (4, "Commando +2", "Triad", "", 1985, GAME), (5, "COMMANDO!", "Triad", "", 1985, GAME)]);
    assert_eq!(there().number(&game("Commando", "Triad", 1985)), Some(5));
    // Each of these is close to one that is there.
    for r in [game("Commando", "Hotline", 1985), game("Commando", "Triad", 1988), release("CSDB-music", "Commando", "Triad", 1985)] { assert_eq!(there().number(&r), None, "{r:?}") }
}

#[test]
fn nothing_is_chosen_when_several_fit() {
    let mut w = world(vec![(1, "Battle Bars", "Illusion", "", 1992, GAME), (2, "Battle Bars", "Illusion", "", 1992, GAME), (3, "Pracker", "A", "", 0, GAME), (4, "Pracker", "B", "", 0, GAME)]);
    assert_eq!(w.number(&game("Battle Bars", "Illusion", 1992)), None);
    assert_eq!(w.number(&game("Pracker", "", 0)), None);
}

/// Acrise cracked Mission II twice in 1992, once with Twins, and the wrong one was chosen.
#[test]
fn a_group_with_one_of_its_own_and_one_with_another_group_gets_neither() {
    let mut w = world(vec![(1, "Mission II", "Acrise", "", 1992, GAME), (2, "Mission II", "Twins", "Acrise", 1992, GAME)]);
    assert_eq!(w.number(&game("Mission II", "Acrise", 1992)), None);
    assert_eq!(w.number(&game("Mission II", "Twins", 1992)), Some(2));
}

#[test]
fn a_release_by_two_groups_is_found_under_either() {
    let mut w = world(vec![(1, "Micro Mouse", "Talent", "Ikari", 1990, GAME)]);
    assert_eq!(w.number(&game("Micro Mouse", "Ikari", 1990)), Some(1));
    assert_eq!(w.number(&game("Micro Mouse", "Talent", 1990)), Some(1));
}

#[test]
fn without_a_group_a_cut_off_answer_is_not_trusted() {
    let many = |n: u32| -> Vec<Row> { std::iter::once((1, "Intro", "Triad", "", 1990, GAME)).chain((2..=n).map(|i| (i, "Intro Maker", "X", "", 1990, GAME))).collect() };
    assert_eq!(world(many(49)).number(&game("Intro", "", 0)), Some(1));
    assert_eq!(world(many(60)).number(&game("Intro", "", 0)), None);
}

/// The server can't search for anything else.
#[test]
fn only_plain_words_are_sent() {
    let mut w = world(vec![(1, "Let's Go (Duck & Cover)", "Tom'n Jerry", "", 1999, DEMO)]);
    let r = release("CSDB-demos", "Let's Go (Duck & Cover)", "Tom'n Jerry", 1999);
    assert_eq!(w.number(&r), Some(1));
    for n in ["'", "%_;--", "\"", "\\", "’"] { w.number(&game(n, "'", 0)); }
    w.number(&game("a'b\\c\"d%e_f;g’h`i", "x'y", 0));
    for url in w.server.asked.borrow().iter() {
        let q = url.split("query=").nth(1).unwrap().replace("%22", "").replace("%20", "").replace("%2B", "");
        assert!(q.chars().all(|c| c.is_ascii_alphanumeric() || ":.-#".contains(c)), "{url}");
    }
}

#[test]
fn one_answer_serves_every_version_of_a_game() {
    let mut w = world(vec![(1, "Commando", "Triad", "", 1985, GAME), (2, "Commando", "Hotline", "", 1986, GAME)]);
    assert_eq!((w.number(&game("Commando", "Triad", 1985)), w.number(&game("Commando", "Hotline", 1986))), (Some(1), Some(2)));
    assert_eq!(w.asked(), 1);
}

#[test]
fn answers_are_kept_even_when_nothing_was_found() {
    let mut w = world(vec![(1, "Commando", "Triad", "", 1985, GAME)]);
    let (there, not) = (game("Commando", "Triad", 1985), game("Missing", "", 0));
    assert_eq!((w.number(&there), w.number(&not)), (Some(1), None));
    let before = w.asked();
    w.app = Assembly::new(Duration::ZERO);
    assert_eq!((w.number(&there), w.number(&not)), (Some(1), None));
    assert_eq!(w.asked(), before);
}

#[test]
fn a_refusal_or_three_failures_in_a_row_stop_the_asking() {
    let mut w = world(vec![]);
    w.server.trouble = "stop";
    for n in ["A1", "B1", "C1"] { w.number(&game(n, "", 0)); w.app.rested() }
    assert_eq!(w.asked(), 1);
    let mut w = world(vec![]);
    w.server.trouble = "down";
    for n in ["A1", "B1", "C1", "D1", "E1"] { w.number(&game(n, "", 0)); w.app.rested() }
    assert_eq!(w.asked(), 3);
    // Trouble says nothing about whether the release is there.
    w.server = Server { rows: vec![(1, "A1", "", "", 0, GAME)], ..Default::default() };
    w.store.remove("assembly", "blocked").unwrap();
    assert_eq!(w.number(&game("A1", "", 0)), Some(1));
}

#[test]
fn it_is_only_asked_about_csdb_releases_once_there_is_an_address_for_csdb() {
    let mut w = world(vec![(1, "Commando", "", "", 0, GAME)]);
    w.number(&release("Gamebase64", "Commando", "", 0));
    // An entry that only has its group's name.
    w.number(&{ let mut e = entry("CSDB-music-year-party-group", "2026/Zoo/C64 Music/01. Triad", 1, "Triad", "Triad", 2026); e.id = None; merge(vec![e]).remove(0) });
    w.store.remove("settings", "email").unwrap();
    w.number(&game("Commando", "", 0));
    assert_eq!(w.asked(), 0);
    set_contact(&w.store, "me@example.org").unwrap();
    assert_eq!(w.number(&game("Commando", "", 0)), Some(1));
}

#[test]
fn a_second_copy_of_the_app_does_not_ask_at_the_same_time() {
    let mut w = world(vec![(1, "Commando", "", "", 0, GAME)]);
    let lock = Some(w._dir.path().join("asking.lock"));
    let mut first = Assembly::new(Duration::ZERO);
    (first.lock, w.app.lock) = (lock.clone(), lock);
    assert_eq!(first.number(&w.store, &w.server, &game("Other", "", 0)), None);
    assert_eq!((w.number(&game("Commando", "", 0)), w.asked()), (None, 1));
    drop(first);
    assert_eq!(w.number(&game("Commando", "", 0)), Some(1));
}
