//! Chooses three demos and three games for a disk from some year.
use crate::{discs::{Disc, Pick, Rng}, index::plain, library::GAMES, model::Release};
use std::collections::HashSet;

/// Every version of a game. One that nobody could date has no maker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Game { pub title: String, pub maker: String, pub versions: Vec<Release>, /** There are too many of these to look up all their versions, so there are none here. */ pub known: Option<Known> }
/// A game that GameBase knows, and about how many versions of it there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known { pub id: u32, pub count: usize, pub educational: bool }
/// Looks up the versions of one of GameBase's games, and the names of the files that are it and not another game.
pub type Versions<'a> = &'a mut dyn FnMut(u32) -> (Vec<Release>, Vec<String>);

/// What there is to choose from. The games with the most versions come first, and only some of the undated ones are here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfYear { pub demos: Vec<Release>, pub games: Vec<Game>, pub undated: Vec<Game> }

/// Best to choose from first. Cracks often have an intro, and the others don't.
const VERSIONS: [&str; 3] = [GAMES, "GAMEBase-games", "OneLoad64"];
const SLOTS: usize = 3;

/// `seen` is what earlier disks from this year had. Also gives the releases that were picked.
pub fn choose(year: i32, all: &OfYear, seen: &HashSet<String>, versions_of: Versions, has_files: &mut dyn FnMut(&Release) -> bool, rng: &mut Rng) -> (Disc, Vec<Release>) {
    let mut seen = seen.clone();
    let (mut picks, mut releases): (Vec<Pick>, Vec<Release>) = (vec![], vec![]);

    let good = |r: &Release| r.rating_hint().is_some_and(|s| s >= 8);
    let fair = |r: &Release| top(r).is_some() || r.rating_hint().is_some_and(|s| s >= 7);
    let any = |_: &Release| true;
    type Wish<'a> = &'a dyn Fn(&Release) -> bool;
    let wishes: [&[Wish]; SLOTS] = [&[&good, &fair, &any], &[&fair, &any], &[&any]];
    let mut had: Vec<String> = vec![];
    for slot in wishes {
        let pools: Vec<Vec<&Release>> = slot.iter().map(|w| all.demos.iter().filter(|r| w(r) && !releases.iter().any(|p| plain(&p.name) == plain(&r.name))).collect()).collect();
        let found = draw(&pools, |r| r.key.clone(), &had, &mut seen, rng, |r| releases.iter().any(|p: &Release| p.group == r.group), |r, _| has_files(r).then(|| (*r).clone()));
        let Some((key, r)) = found else { continue };
        had.push(key);
        picks.push(Pick { key: r.key.clone(), reason: about(&r, year), versions: 1, ..Default::default() });
        releases.push(r);
    }

    // The best known, by how many versions there are.
    let popular = &all.games[..all.games.len().min((all.games.len() / 4).clamp(10, 100))];
    let (popular, dated, undated): (Vec<&Game>, Vec<&Game>, Vec<&Game>) = (popular.iter().collect(), all.games.iter().collect(), all.undated.iter().collect());
    // Dated games start again when all have been seen. Undated ones only stand in for them if there are too few for one disk.
    let known = [vec![popular, dated.clone()], vec![undated.clone()]];
    let any: Vec<&Game> = dated.into_iter().filter(|g| !g.known.as_ref().is_some_and(|k| k.educational)).collect();
    let surprise = if rng.below(2) == 0 { [vec![undated], vec![any]] } else { [vec![any], vec![undated]] };
    let mut had: Vec<String> = vec![];
    for choices in [&known, &known, &surprise] {
        let found = choices.iter().find_map(|pools| draw(pools, |g| format!("game {}", g.title), &had, &mut seen, rng, |_| false, |g, rng| {
            let (found, files) = g.known.as_ref().map(|k| versions_of(k.id)).unwrap_or_default();
            let mut versions: Vec<&Release> = g.versions.iter().chain(&found).collect();
            let count = versions.len();
            rng.shuffle(&mut versions);
            versions.sort_by_key(|r| VERSIONS.iter().position(|c| r.entries.iter().any(|e| e.collection == *c)).unwrap_or(VERSIONS.len()));
            Some((versions.into_iter().find(|r| has_files(r))?.clone(), g.maker.clone(), count, all.games.iter().any(|d| d.title == g.title), g.known.as_ref().map(|k| k.id), files))
        }));
        let Some((key, (r, maker, versions, dated, game, files))) = found else { continue };
        had.push(key);
        let reason = if dated { format!("{year} {maker}").trim_end().to_string() } else { "Year unknown".into() };
        picks.push(Pick { key: r.key.clone(), reason, versions, game, files });
        releases.push(r);
    }
    (Disc { picks, seen, ..Default::default() }, releases)
}

/// Takes something at random from the first pool that has anything new, or else from the first that has anything.
/// `avoid` is put off if there is a choice, and `take` may turn something down.
fn draw<T, R>(pools: &[Vec<&T>], key: impl Fn(&T) -> String, had: &[String], seen: &mut HashSet<String>, rng: &mut Rng, avoid: impl Fn(&T) -> bool, mut take: impl FnMut(&T, &mut Rng) -> Option<R>) -> Option<(String, R)> {
    for new in [true, false] {
        for pool in pools {
            let mut pool: Vec<(&T, String)> = pool.iter().map(|t| (*t, key(t))).filter(|(_, k)| !had.contains(k) && (!new || !seen.contains(k))).collect();
            rng.shuffle(&mut pool);
            pool.sort_by_cached_key(|(t, _)| avoid(t));
            let Some((k, r)) = pool.into_iter().find_map(|(t, k)| Some((k, take(t, rng)?))) else { continue };
            // Everything has had its turn, so start again.
            if !new { for p in pools { for t in p { let k = key(t); if !had.contains(&k) { seen.remove(&k); } } } }
            seen.insert(k.clone());
            return Some((k, r))
        }
    }
    None
}

/// Its place among its year's best, and what kind of best that is.
fn top(r: &Release) -> Option<(u32, &'static str)> {
    r.entries.iter().find_map(|e| {
        let kind = match e.collection.as_str() { "CSDB-demos-year-top20" => "demo", "CSDB-demos-onefile-year-top20" => "one-file demo", _ => return None };
        Some((e.path.split('/').nth(1)?.split_once('.')?.0.trim().parse().ok()?, kind))
    })
}
fn about(r: &Release, year: i32) -> String {
    // The list files unrated demos under 1.
    if let Some(s) = r.rating_hint().filter(|s| *s > 1) { return format!("Rated {s} on CSDb") }
    top(r).map_or("Wildcard".into(), |(n, kind)| format!("No. {n} {kind} of {year}"))
}
