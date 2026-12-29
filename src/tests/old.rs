use super::entry;
use crate::{discs::{Disc, Rng}, model::*, old::*};
use std::collections::HashSet;

fn demo(id: u32, group: &str, places: &[(&str, &str)]) -> Release {
    let entries = std::iter::once(("CSDB-demos-year", "1988/x")).chain(places.iter().copied()).map(|(c, p)| entry(c, p, id, &format!("Demo {id}"), group, 1988)).collect();
    merge(entries).remove(0)
}
fn rated(id: u32, group: &str, stars: u8) -> Release { demo(id, group, &[("CSDB-demos-rating-year-group", &format!("{stars}/1988/G/Demo"))]) }
fn version(game: &str, collection: &str, n: usize) -> Release {
    Release { key: format!("{game}|{collection}|{n}"), id: None, name: game.into(), group: format!("Crew {n}"), year: 0, kind: Kind::Game, entries: vec![Entry { version: String::new(), collection: collection.into(), path: n.to_string(), id: None, name: game.into(), group: String::new(), year: 0 }] }
}
fn game(name: &str, maker: &str, cracks: usize) -> Game { Game { title: name.into(), maker: maker.into(), versions: (0..cracks).map(|n| version(name, "CSDB-games", n)).collect(), known: None } }
/// Forty dated games, the first with the most versions, and ten without a year.
fn year() -> OfYear {
    let mut demos = vec![rated(1, "Ash", 9), rated(2, "Bros", 8), demo(3, "Light", &[("CSDB-demos-onefile-year-top20", "1988/02. Demo 3")]), demo(4, "Agile", &[("CSDB-demos-year-top20", "1988/6. Demo 4")])];
    demos.extend((10..40).map(|n| demo(n, &format!("Group {n}"), &[])));
    OfYear { demos, games: (0..40).map(|n| game(&format!("g{n}"), "Thalamus", 41 - n)).collect(), undated: (0..10).map(|n| game(&format!("u{n}"), "", 1)).collect() }
}
fn draw(all: &OfYear, seen: &HashSet<String>, empty: &[&str], seed: u64) -> (Disc, Vec<Release>) {
    let made = choose(1988, all, seen, &mut |id| (vec![version(&format!("k{id}"), "GAMEBase-games", 0)], vec![format!("{id}.d64")]), &mut |r| !empty.iter().any(|e| r.key.contains(e)), &mut Rng(seed));
    assert_eq!(made.0.picks.iter().map(|p| &p.key).collect::<Vec<_>>(), made.1.iter().map(|r| &r.key).collect::<Vec<_>>());
    made
}
fn none() -> HashSet<String> { HashSet::new() }

#[test]
fn a_disk_has_three_demos_and_three_games() {
    let (all, mut undated) = (year(), 0);
    for seed in 0..50 {
        let (_, r) = draw(&all, &none(), &[], seed);
        assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>(), [[Kind::Demo; 3], [Kind::Game; 3]].concat());
        assert!([1, 2].contains(&r[0].id.unwrap()), "rated 8 or more");
        assert!(r[1].id.unwrap() < 10, "a top 20, or rated");
        assert_eq!(r[..3].iter().map(|r| &r.group).collect::<HashSet<_>>().len(), 3);
        // The most popular quarter.
        for g in &r[3..5] { assert!(g.name[1..].parse::<usize>().unwrap() < 10 && g.name.starts_with('g'), "{}", g.name) }
        assert_eq!(r[3..].iter().map(|r| &r.name).collect::<HashSet<_>>().len(), 3);
        undated += usize::from(r[5].name.starts_with('u'));
    }
    assert!((10..=40).contains(&undated), "{undated} surprises of 50");
}

#[test]
fn another_disk_repeats_nothing_until_everything_has_been_seen() {
    let all = OfYear { demos: std::iter::once(rated(1, "Ash", 9)).chain((10..15).map(|n| demo(n, "G", &[]))).collect(), games: (0..6).map(|n| game(&format!("g{n}"), "", 2)).collect(), undated: vec![] };
    for seed in 0..50 {
        let (one, first) = draw(&all, &none(), &[], seed);
        let (two, second) = draw(&all, &one.seen, &[], seed + 100);
        let names: HashSet<&String> = first.iter().chain(&second).map(|r| &r.name).collect();
        assert_eq!(names.len(), 12);
        // Then it starts again.
        assert_eq!(draw(&all, &two.seen, &[], seed).1.len(), 6);
    }
}

#[test]
fn a_reason_is_only_given_if_it_is_true() {
    let mut said = HashSet::new();
    for seed in 0..50 {
        let (d, r) = draw(&year(), &none(), &[], seed);
        for (p, r) in d.picks.iter().zip(&r) {
            let right = match (r.id, r.name.as_bytes()[0]) {
                (Some(1), _) => "Rated 9 on CSDb", (Some(2), _) => "Rated 8 on CSDb",
                (Some(3), _) => "No. 2 one-file demo of 1988", (Some(4), _) => "No. 6 demo of 1988",
                (Some(_), _) => "Wildcard", (_, b'g') => "1988 Thalamus", _ => "Year unknown",
            };
            assert_eq!(p.reason, right);
            said.insert(p.reason.clone());
        }
    }
    assert_eq!(said.len(), 7);
}

#[test]
fn a_crack_is_chosen_before_a_version_without_an_intro() {
    let versions = vec![version("g", "OneLoad64", 0), version("g", "GAMEBase-games", 0), version("g", "CSDB-games", 1), version("g", "CSDB-games", 2), version("g", "CSDB-games", 3)];
    let all = OfYear { games: vec![Game { title: "g".into(), versions, ..Default::default() }], ..Default::default() };
    let ran = |empty: &[&str]| (0..50).map(|s| draw(&all, &none(), empty, s).1.remove(0).key).collect::<HashSet<_>>();
    let set = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<HashSet<_>>();
    assert_eq!(ran(&["CSDB-games|3"]), set(&["g|CSDB-games|1", "g|CSDB-games|2"]));
    assert_eq!(ran(&["CSDB"]), set(&["g|GAMEBase-games|0"]));
    assert_eq!(ran(&["CSDB", "GAMEBase"]), set(&["g|OneLoad64|0"]));
}

#[test]
fn undated_games_fill_a_year_that_has_none() {
    let (d, r) = draw(&OfYear { games: vec![], ..year() }, &none(), &[], 1);
    assert_eq!(r.len(), 6);
    assert!(d.picks[3..].iter().all(|p| p.reason == "Year unknown"));
}

#[test]
fn a_year_with_too_little_gives_a_shorter_disk() {
    let all = OfYear { demos: vec![demo(1, "A", &[]), demo(2, "A", &[])], ..Default::default() };
    assert_eq!(draw(&all, &none(), &[], 1).1.len(), 2);
    assert_eq!(draw(&all, &none(), &["1", "2"], 1).1.len(), 0);
}

#[test]
fn one_demo_filed_twice_is_only_picked_once() {
    let mut copy = demo(2, "", &[("CSDB-demos-onefile-year-top20", "1988/01. Demo 1")]);
    copy.name = "Demo 1".into();
    let all = OfYear { demos: vec![rated(1, "Ash", 9), copy], ..Default::default() };
    for seed in 0..20 { assert_eq!(draw(&all, &none(), &[], seed).1.len(), 1) }
}

#[test]
fn a_quiet_year_keeps_its_dated_games() {
    let all = OfYear { games: (0..6).map(|n| game(&format!("g{n}"), "Maker", 1)).collect(), undated: (0..100).map(|n| game(&format!("u{n}"), "", 1)).collect(), ..Default::default() };
    let mut seen = none();
    for seed in 0..30 {
        let (d, r) = draw(&all, &seen, &[], seed);
        assert!(r[..2].iter().all(|g| g.name.starts_with('g')), "disk {seed}");
        seen = d.seen;
    }
}

#[test]
fn an_educational_game_is_never_the_surprise() {
    let known = |id: u32, count, educational| Game { title: format!("k{id}"), known: Some(Known { id, count, educational }), ..Default::default() };
    // Only the first ten are popular enough for the other two.
    let all = OfYear { games: (0..10).map(|n| known(n, 20, false)).chain((10..40).map(|n| known(n, 1, n > 11))).collect(), ..Default::default() };
    for seed in 0..50 {
        let (d, _) = draw(&all, &none(), &[], seed);
        assert!(d.picks.len() == 3 && d.picks.iter().all(|p| p.game.unwrap() < 12), "{:?}", d.picks);
        assert!(d.picks.iter().all(|p| p.files == [format!("{}.d64", p.game.unwrap())]));
    }
}

#[test]
fn a_busy_year_still_starts_with_games_that_many_have() {
    let all = OfYear { games: (0..2000).map(|n| game(&format!("g{n}"), "", 1)).collect(), ..Default::default() };
    for seed in 0..50 { for g in &draw(&all, &none(), &[], seed).1[..2] { assert!(g.name[1..].parse::<usize>().unwrap() < 100, "{}", g.name) } }
}
