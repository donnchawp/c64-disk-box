use super::entry;
use crate::{discs::*, model::*};
use std::collections::{HashMap, HashSet};

const TODAY: &str = "2026-12-26";

#[derive(Default)]
struct Known { dates: HashMap<u32, (&'static str, f32)>, empty: HashSet<u32>, down: bool }
impl Source for Known {
    fn details(&mut self, id: u32) -> Option<Details> {
        if self.down { return None }
        let (date, rating) = self.dates.get(&id).copied().unwrap_or(("2026-12-01", 0.0));
        Some(Details { date: Some(date.into()), rating, ..Default::default() })
    }
    fn has_files(&mut self, r: &Release) -> bool { !r.id.is_some_and(|i| self.empty.contains(&i)) }
}
fn game(id: u32, name: &str, group: &str) -> Entry { entry("CSDB-games", &format!("{name}/{group}"), id, name, group, 2026) }
fn demo(id: u32, name: &str, stars: u8) -> Entry { entry("CSDB-demos-rating-year-group", &format!("{stars}/2026/G/{name}"), id, name, "G", 2026) }
fn update() -> Vec<Release> {
    let mut e = vec![demo(1, "Great", 9), demo(2, "Fine", 8), demo(3, "Poor", 3)];
    e.extend((10..14).map(|i| game(i, &format!("Liked {i}"), "Fairlight")));
    e.extend((20..24).map(|i| game(i, &format!("Other {i}"), "Nobody")));
    merge(e)
}
fn liked() -> HashSet<String> { ["Fairlight".to_string()].into() }
fn ids(d: &Disc) -> Vec<u32> { d.picks.iter().map(|p| p.key.parse().unwrap()).collect() }
fn disc(all: &[Release], seen: &HashSet<String>, k: &mut Known, seed: u64) -> Disc { make_disc(all, &liked(), seen, k, TODAY, &mut Rng(seed)) }

#[test]
fn disc_has_a_top_demo_a_liked_game_and_a_wildcard() {
    for seed in 0..20 {
        let d = disc(&update(), &HashSet::new(), &mut Known { dates: [(1, ("2026-11-28", 9.5)), (2, ("2026-11-28", 8.1))].into(), ..Default::default() }, seed);
        let i = ids(&d);
        assert!([1, 2].contains(&i[0]) && (10..14).contains(&i[1]) && (20..24).contains(&i[2]), "{i:?}");
        assert!(d.picks[0].reason.starts_with("Rated 9.5") || d.picks[0].reason.starts_with("Rated 8.1"));
        assert_eq!((d.picks[1].reason.as_str(), d.picks[2].reason.as_str()), ("Because you like Fairlight", "Wildcard"));
    }
}

#[test]
fn with_no_liked_groups_both_games_are_wildcards() {
    let d = make_disc(&update(), &HashSet::new(), &HashSet::new(), &mut Known::default(), TODAY, &mut Rng(1));
    assert_eq!((d.picks.len(), d.picks[1].reason.as_str(), d.picks[2].reason.as_str()), (3, "Wildcard", "Wildcard"));
    assert_ne!(d.picks[1].key, d.picks[2].key);
}

#[test]
fn another_disc_repeats_nothing_until_it_runs_out() {
    let (all, mut k) = (update(), Known::default());
    let (mut seen, mut games) = (HashSet::new(), vec![]);
    for n in 0..4 { let d = disc(&all, &seen, &mut k, n); seen = d.seen.clone(); games.extend(ids(&d)[1..].to_vec()) }
    assert_eq!(games.iter().collect::<HashSet<_>>().len(), 8);
    // All eight games have been out, so they start again instead of leaving gaps.
    assert_eq!(disc(&all, &seen, &mut k, 9).picks.len(), 3);
}

#[test]
fn old_releases_are_not_picked() {
    let mut e = vec![entry("CSDB-games", "Old/X", 30, "Old", "X", 1988), game(31, "Last Winter", "X"), game(32, "New", "X"), game(33, "Newer", "X")];
    e[1].year = 2025;
    let mut k = Known { dates: [(31, ("2025-12-20", 0.0)), (32, ("2025-12-27", 0.0))].into(), ..Default::default() };
    for seed in 0..10 {
        let got: HashSet<u32> = ids(&disc(&merge(e.clone()), &HashSet::new(), &mut k, seed)).into_iter().collect();
        assert_eq!(got, [32, 33].into());
    }
}

#[test]
fn releases_without_files_are_not_picked() {
    let mut k = Known { empty: [1, 10, 11, 12, 20, 21, 22].into(), ..Default::default() };
    assert_eq!(ids(&disc(&update(), &HashSet::new(), &mut k, 3)), [2, 13, 23]);
}

#[test]
fn disc_is_still_made_when_csdb_is_down() {
    let d = disc(&update(), &HashSet::new(), &mut Known { down: true, ..Default::default() }, 3);
    assert_eq!(d.picks.len(), 3);
    assert!(["Rated 9 on CSDb", "Rated 8 on CSDb"].contains(&d.picks[0].reason.as_str()));
}

#[test]
fn undated_games_say_so() {
    let mut e = game(0, "Mystery", "X"); (e.id, e.year) = (None, 0);
    let d = disc(&merge(vec![e]), &HashSet::new(), &mut Known::default(), 1);
    assert_eq!(d.picks.iter().map(|p| p.reason.as_str()).collect::<Vec<_>>(), ["New to your library, date unknown"]);
}

#[test]
fn unrated_demos_are_used_only_when_nothing_is_rated_highly() {
    let d = disc(&merge(vec![demo(3, "Poor", 3), entry("CSDB-demos-year", "2026/G/New", 4, "New", "G", 2026)]), &HashSet::new(), &mut Known::default(), 1);
    assert_eq!(d.picks[0].reason, "Not rated yet");
}

#[test]
fn cracks_of_one_game_share_a_tile_and_different_games_do_not() {
    let same = [["Mappy +2D", "Mappy V1.01 +6DH"], ["Gacek +3D", "Gacek Preview 2 +2D"], ["Icy Escort +", "Icy Escort +3HD"], ["Toki Remastered Preview +4D", "Toki Remastered [reu]"]];
    let differ = [["Zork I The Great Underground Empire &DSMap", "Zork II The Wizard of Frobozz &DSMap"], ["Snowplough 2 +2D", "Snowplough 3 +2D"], ["+4", "++"]];
    let tiles = |n: [&str; 2]| group_versions(merge(vec![game(1, n[0], "A"), game(2, n[1], "B")])).len();
    for n in same { assert_eq!(tiles(n), 1, "{n:?}") }
    for n in differ { assert_eq!(tiles(n), 2, "{n:?}") }
    // Demos that happen to share a name are different works.
    let demos = merge(vec![entry("CSDB-demos-year", "a", 1, "Xmas", "A", 2026), entry("CSDB-demos-year", "b", 2, "Xmas", "B", 2026)]);
    assert_eq!(group_versions(demos).len(), 2);
}

#[test]
fn five_new_entries_make_a_competition_disc() {
    let party = |name: &str, n: u32, from: u32| (0..n).map(|i| entry("CSDB-music-year-party-group", &format!("2026/{name}/C64 Music/0{}. G{i}", i + 1), from + i, "T", "G", 2026)).collect::<Vec<_>>();
    let all = merge([party("Small 2026", 4, 1), party("Big 2026", 5, 50)].concat());
    assert_eq!(competitions(&all), [(2026, "Big 2026".to_string())]);
}

#[test]
fn filter_uses_twelve_months_not_the_calendar_year() {
    let f = Filter { recent: true, ..Default::default() };
    let r = |y| { let mut e = game(1, "X", "G"); e.year = y; merge(vec![e]).remove(0) };
    let d = |s: &str| Details { date: Some(s.into()), ..Default::default() };
    assert!(f.matches(&r(2026), Some(&d("2026-02-01")), "2027-01-10"));
    assert!(!f.matches(&r(2026), Some(&d("2026-01-01")), "2027-01-10"));
    assert!(f.matches(&r(2026), None, "2027-01-10") && !f.matches(&r(2025), None, "2027-01-10"));
}

#[test]
fn small_competitions_can_be_searched_for() {
    let r = merge(vec![entry("CSDB-demos-year-party-group", "2026/Tiny Party 2026/C64 Demo/01. X", 1, "Dream", "X", 2026)]).remove(0);
    assert!(Filter { text: "tiny party".into(), ..Default::default() }.matches(&r, None, TODAY));
}

#[test]
fn filter_by_kind_ai_and_words() {
    let r = merge(vec![game(1, "Bomb Jack +2D", "Shadow")]).remove(0);
    let ai = Details { ai: true, ..Default::default() };
    let f = |f: Filter| f.matches(&r, Some(&ai), TODAY);
    assert!(f(Filter::default()) && !f(Filter { hide_ai: true, ..Default::default() }));
    assert!(f(Filter { kind: Some(Kind::Game), text: "shadow bomb".into(), ..Default::default() }));
    assert!(!f(Filter { kind: Some(Kind::Demo), ..Default::default() }) && !f(Filter { text: "jill".into(), ..Default::default() }));
}

#[test]
fn note_only_states_what_is_in_the_update() {
    let mut e = vec![game(1, "A", "Shadow"), game(2, "B", "Shadow"), game(3, "C", "X"), demo(4, "D", 9)];
    e.push(entry("CSDB-discmags", "R/RapidNews #29", 5, "RapidNews #29", "Excess", 2026));
    assert_eq!(note_text(&merge(e)), "5 releases on this one: 3 games, 2 of them from Shadow, and 1 demo. RapidNews #29 is in too.");
}
