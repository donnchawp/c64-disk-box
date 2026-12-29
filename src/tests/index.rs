use super::entry;
use crate::{folders::Copy, index::*, model::{Entry, Kind}};

fn copy(path: &str, title: &str, group: &str) -> Copy { Copy { path: path.into(), title: Some(title.into()), group: Some(group.to_string()).filter(|g| !g.is_empty()), year: 0, label: String::new(), files: vec![] } }
fn index(all: &[(&str, &[(&str, &str)])], lists: &[Entry]) -> (tempfile::TempDir, Index) {
    let d = tempfile::tempdir().unwrap();
    let i = Index::open(&d.path().join("library.db")).unwrap();
    for (collection, copies) in all {
        let copies: Vec<Copy> = copies.iter().map(|(t, g)| copy(&format!("A/{g}/{t}"), t, g)).collect();
        i.replace(collection, "1", &copies).unwrap();
    }
    i.combine(lists).unwrap();
    (d, i)
}
fn search(i: &Index, text: &str) -> Found { i.look(&Query::Text { text: text.into(), kind: None }).unwrap() }
/// Name, group and how many collections each found release is in.
fn items(f: &Found) -> Vec<(&str, &str, usize)> { f.items.iter().map(|i| (i.release.name.as_str(), i.release.group.as_str(), i.release.entries.len())).collect() }
fn groups(g: &[Group]) -> Vec<&str> { g.iter().map(|g| g.name.as_str()).collect() }

#[test]
fn a_release_in_several_collections_is_found_once() {
    let (_d, i) = index(&[
        ("CSDB-demos", &[("Edge of Disgrace", "Booze Design")]),
        ("CSDB-demos-year", &[("Edge of Disgrace!", "Booze Design")]),
        ("CSDB-demos-top200", &[("Edge of Disgrace", "")]),
        // Another collection of games, which may hold a different version.
        ("CSDB-games", &[("Zaxxon", "Synapse")]), ("GAMEBase-games", &[("Zaxxon", "")]),
    ], &[entry("CSDB-demos-year", "A/Booze Design/Edge of Disgrace!", 72550, "Edge of Disgrace", "Booze Design", 2008)]);
    let f = search(&i, "edge of disgrace");
    assert_eq!(items(&f), [("Edge of Disgrace", "Booze Design", 3)]);
    assert_eq!((f.items[0].release.id, f.items[0].release.year), (Some(72550), 2008));
    // Both Zaxxons share a row but stay separate versions.
    let f = search(&i, "zaxxon");
    assert_eq!((f.items.len(), f.items[0].versions), (1, 2));
    assert_eq!(i.look(&Query::Versions(f.items[0].family.clone())).unwrap().items.len(), 2);
}

#[test]
fn different_cracks_stay_apart() {
    let (_d, i) = index(&[("CSDB-games", &[("Uridium +2D", "Triad"), ("Uridium +3", "Triad"), ("Uridium", "Triad")]), ("CSDB-easyflash", &[("Uridium +", "Triad")])], &[]);
    let f = i.look(&Query::Group { name: "TRIAD".into(), kind: None }).unwrap();
    assert_eq!(items(&f), [("Uridium", "Triad", 1), ("Uridium +", "Triad", 1), ("Uridium +2D", "Triad", 1), ("Uridium +3", "Triad", 1)]);
}

#[test]
fn copies_that_might_be_different_are_both_reachable() {
    let (_d, i) = index(&[
        // Two folders in one collection can't be the same release, however alike their names.
        ("CSDB-demos", &[("What", "Light"), ("What?", "Light"), ("Intro", "Dane"), ("Intro", "Triad")]),
        ("CSDB-demos-year", &[("What", "Light")]),
        // Nothing says which Intro this is.
        ("CSDB-demos-top200", &[("Intro", "")]),
    ], &[]);
    let paths = |t: &str| { let mut p: Vec<String> = search(&i, t).items.iter().map(|i| format!("{} {}", i.release.entries[0].collection, i.release.entries[0].path)).collect(); p.sort(); p };
    assert_eq!(paths("what"), ["CSDB-demos A/Light/What", "CSDB-demos A/Light/What?", "CSDB-demos-year A/Light/What"]);
    assert_eq!(paths("intro"), ["CSDB-demos A/Dane/Intro", "CSDB-demos A/Triad/Intro", "CSDB-demos-top200 A//Intro"]);
}

fn fairlight() -> (tempfile::TempDir, Index) {
    index(&[("CSDB-demos", &[("Legacy", "Fairlight"), ("Another", "Fairlight"), ("The Fairlight Story", "Dane"), ("Fairlight Intro", "Triad"), ("Fairlight", "Light"), ("One", "Fairlight TV"), ("Çe Çe", "Älva"), ("Unrelated", "F4CG"), ("They", "Dane"), ("The Longest Name of All", "Dane")]), ("HVSC-musicians", &[("Commando", "Hubbard Rob")]), ("CSDB-games", &[("Commando", "Triad")])], &[])
}

#[test]
fn groups_come_first_and_exact_names_before_partial_ones() {
    let (_d, i) = fairlight();
    let f = search(&i, "Fairlight");
    assert_eq!(groups(&f.groups), ["Fairlight", "Fairlight TV"]);
    assert_eq!(f.groups[0].releases, 2);
    // What the group made is behind the group.
    assert_eq!(items(&f).iter().map(|x| x.0).collect::<Vec<_>>(), ["Fairlight", "Fairlight Intro", "The Fairlight Story"]);
    // Whole words before parts of longer ones.
    assert_eq!(items(&search(&i, "the")).iter().map(|x| x.0).take(3).collect::<Vec<_>>(), ["The Fairlight Story", "The Longest Name of All", "They"]);
    // A name and its group can be typed together.
    assert_eq!(items(&search(&i, "fairlight legacy")), [("Legacy", "Fairlight", 1)]);
    assert_eq!(groups(&search(&i, "rob hubbard").groups), ["Hubbard Rob"]);
    // Of two exact names, what is watched or played comes before what is heard.
    assert_eq!(items(&search(&i, "commando")).iter().map(|x| x.1).collect::<Vec<_>>(), ["Triad", "Hubbard Rob"]);
    let only = i.look(&Query::Text { text: "fairlight".into(), kind: Some(Kind::Music) }).unwrap();
    assert_eq!(only.all_items, 0);
}

#[test]
fn short_and_accented_names_are_found() {
    let (_d, i) = fairlight();
    assert_eq!(groups(&search(&i, "f4").groups), ["F4CG"]);
    assert_eq!(items(&search(&i, "an")), [("Another", "Fairlight", 1)]);
    // The same accent can be stored as one letter or two.
    for typed in ["ce ce", "Çe", "C\u{327}e"] { assert_eq!(items(&search(&i, typed)), [("Çe Çe", "Älva", 1)], "{typed}") }
    assert_eq!(groups(&search(&i, "a\u{308}lva").groups), ["Älva"]);
}

#[test]
fn a_small_spelling_slip_still_finds_it() {
    let (_d, i) = fairlight();
    let f = search(&i, "legasy");
    assert!(f.items.is_empty());
    assert_eq!(f.close.iter().map(|i| i.release.name.as_str()).collect::<Vec<_>>(), ["Legacy"]);
    assert_eq!(groups(&search(&i, "fairlite").close_groups)[0], "Fairlight");
    // Guesses are only for when there's little else.
    assert!(search(&i, "legacy").close.is_empty());
}

#[test]
fn a_damaged_index_is_made_again() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("library.db");
    std::fs::write(&file, vec![7u8; 9000]).unwrap();
    let i = Index::open(&file).unwrap();
    i.replace("CSDB-demos", "1", &[copy("A/B/C", "C", "B")]).unwrap();
    i.combine(&[]).unwrap();
    assert_eq!(i.count(), 1);
}

/// Starts with one demo, changes something, and gives the key it had and the key it has.
fn keys(before: &[Entry], after: &[Entry], more: &[&str]) -> (String, String, Index, tempfile::TempDir) {
    let (d, i) = index(&[("CSDB-demos", &[("First", "Light")])], before);
    let key = |i: &Index| search(i, "first").items.into_iter().find(|x| x.release.entries[0].path == "A/Light/First").unwrap().release.key;
    let old = key(&i);
    let copies: Vec<Copy> = std::iter::once(&"First").chain(more).map(|t| copy(&format!("A/Light/{t}"), t, "Light")).collect();
    i.replace("CSDB-demos", "2", &copies).unwrap();
    i.combine(after).unwrap();
    let new = key(&i);
    (old, new, i, d)
}
fn listed(id: u32, name: &str, group: &str) -> Entry { entry("CSDB-demos", "A/Light/First", id, name, group, 1990) }

#[test]
fn a_release_can_be_followed_when_its_key_changes() {
    // A second folder with the same name turns up.
    let (old, new, i, _d) = keys(&[], &[], &["First!"]);
    assert_ne!(old, new);
    assert_eq!(i.new_key(&old), Some(new.clone()));
    // Still known after the library is read again.
    i.combine(&[]).unwrap();
    assert_eq!(i.new_key(&old), Some(new));
    // A list spells it differently.
    let (old, new, i, _d) = keys(&[], &[listed(77, "The First", "TempesT")], &[]);
    assert_eq!((i.new_key(&old).as_deref(), new.as_str()), (Some("77"), "77"));
    // A list that gives two numbers doesn't take away the one it had.
    let (old, new, ..) = keys(&[listed(77, "First", "Light")], &[listed(77, "First", "Light"), listed(78, "Another", "Light")], &[]);
    assert_eq!((old.as_str(), new.as_str()), ("77", "77"));
}

#[test]
fn a_number_goes_to_the_folder_its_list_names() {
    // The list gives the whole path, with the range that the index leaves out.
    let d = tempfile::tempdir().unwrap();
    let i = Index::open(&d.path().join("library.db")).unwrap();
    i.replace("CSDB-games", "1", &[copy("Traz/Fairlight/Traz +3DHF", "Traz +3DHF", "Fairlight")]).unwrap();
    i.combine(&[entry("CSDB-games", "T/THOM - TRAZ/Traz/Fairlight/Traz +3DHF", 266706, "Traz +3", "FLT", 2026)]).unwrap();
    assert_eq!(search(&i, "traz").items[0].release.id, Some(266706));
    // A neighbour with the same name as the list's isn't that release.
    let (_, _, i, _d) = keys(&[], &[entry("CSDB-demos", "A/Light/First [ntsc]", 5, "First", "Light", 1990)], &["First [ntsc]"]);
    assert_eq!(search(&i, "first").items.len(), 2);
}

#[test]
fn a_release_by_two_groups_is_on_both_pages() {
    let two = [copy("P/Power/Acid", "Acid", "Power"), copy("U/Unit/Acid", "Acid", "Unit")];
    let d = tempfile::tempdir().unwrap();
    let i = Index::open(&d.path().join("library.db")).unwrap();
    i.replace("CSDB-demos", "1", &two).unwrap();
    i.combine(&two.each_ref().map(|c| entry("CSDB-demos", &c.path, 9, "Acid", c.group.as_deref().unwrap(), 1990))).unwrap();
    for g in ["Power", "Unit"] {
        assert_eq!(i.look(&Query::Group { name: g.into(), kind: None }).unwrap().all_items, 1, "{g}");
        assert_eq!(search(&i, g).groups[0].releases, 1, "{g}");
    }
}

#[test]
fn an_index_that_is_only_busy_is_not_thrown_away() {
    let (d, i) = fairlight();
    let file = d.path().join("library.db");
    let other = rusqlite::Connection::open(&file).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE; DELETE FROM sources;").unwrap();
    let _ = Index::open(&file);
    other.execute_batch("ROLLBACK").unwrap();
    assert!(i.count() > 0 && Index::look_at(&file).unwrap().count() > 0);
}

/// An index of competitions: collection, then "year/name/category/place. group".
fn competitions(all: &[(&str, &[&str])]) -> (tempfile::TempDir, Index) {
    let d = tempfile::tempdir().unwrap();
    let i = Index::open(&d.path().join("library.db")).unwrap();
    for (c, paths) in all {
        let copies: Vec<Copy> = paths.iter().map(|p| Copy { title: None, label: "A competition".into(), ..copy(p, "", p.rsplit(". ").next().unwrap()) }).collect();
        i.replace(&format!("CSDB-{c}-year-party-group"), "1", &copies).unwrap();
    }
    i.combine(&[]).unwrap();
    (d, i)
}
fn names(f: &Found) -> Vec<(i32, &str, usize)> { f.competitions.iter().map(|c| (c.year, c.name.as_str(), c.entries)).collect() }

#[test]
fn a_competition_in_several_folders_is_listed_once_in_its_own_year() {
    let (_d, i) = competitions(&[
        ("demos", &["2013/Zoo 2013/C64 Demo/01. A", "2013/Zoo 2013/C64 Demo/02. B", "1991/Meeting/C64 Demo/A", "1992/Meeting/C64 Demo/A", "2013/Big 2013/C64 Demo/A", "2013/Big 2013/C64 Demo/B", "2013/Big 2013/C64 Demo/C", "2013/Big 2013/C64 Demo/D"]),
        ("graphics", &["2013/ZOO 2013/C64 Graphics/01. C"]),
    ]);
    let year = |y| i.look(&Query::Year(y)).unwrap();
    assert_eq!(names(&year(2013)), [(2013, "Big 2013", 4), (2013, "Zoo 2013", 3)]);
    assert_eq!(year(2013).competitions[1].kinds, [Kind::Demo, Kind::Graphics]);
    assert_eq!((names(&year(1991)), names(&year(1992))), (vec![(1991, "Meeting", 1)], vec![(1992, "Meeting", 1)]));
    // It opens on the newest, and only offers years that have any.
    assert_eq!((year(0).competitions, year(0).years), (year(2013).competitions, vec![2013, 1992, 1991]));
}

#[test]
fn competitions_are_found_by_name_and_year_and_know_their_other_years() {
    let (_d, i) = competitions(&[("demos", &["2019/Syntax 2019/C64 Demo/01. A", "2021/Syntax 2021/C64 Demo/01. A", "2021/Transmission64/C64 Demo/01. A", "2023/Transmission64 2023/C64 Demo/01. A", "1996/X96/C64 Demo/01. A", "2026/X2026/C64 Demo/01. A", "2020/BCC Party #14/C64 Demo/01. A", "2021/BCC Party #15/C64 Demo/01. A", "1998/No Syntax/C64 Demo/01. A"])]);
    let found = |t: &str| names(&search(&i, t)).into_iter().map(|c| c.1.to_string()).collect::<Vec<_>>();
    assert_eq!(found("syntax"), ["Syntax 2021", "Syntax 2019", "No Syntax"]);
    assert_eq!(found("syntax 2019"), ["Syntax 2019"]);
    assert_eq!(found("transmission64 2021"), ["Transmission64"]);
    let others = |year, name: &str| names(&i.look(&Query::Series { year, name: name.into() }).unwrap()).into_iter().map(|c| c.0).collect::<Vec<_>>();
    assert_eq!((others(2026, "X2026"), others(2021, "Transmission64"), others(2020, "BCC Party #14"), others(1998, "No Syntax")), (vec![1996], vec![2023], vec![2021], vec![]));
}

#[test]
fn a_year_has_its_demos_and_dated_games() {
    let (_d, i) = index(&[("CSDB-games", &[("The Last Ninja +4", "Triad"), ("Last Ninja", "Ikari"), ("Commando", "Triad"), ("Mystery", "Triad"), ("Listed", "Triad")])], &[entry("CSDB-games", "A/Triad/Listed", 5, "Listed", "Triad", 2026)]);
    let demos: Vec<Copy> = [("Old", 1987), ("Older", 1986)].map(|(n, year)| Copy { year, ..copy(&format!("{year}/Light/{n}"), n, "Light") }).into();
    i.replace("CSDB-demos-year", "1", &demos).unwrap();
    // Nobody could say what this entry is called.
    i.replace("CSDB-demos-year-party-group", "1", &[Copy { year: 1987, title: None, label: "Party, Demo".into(), ..copy("1987/Party/Demo/01. Light", "", "Light") }]).unwrap();
    i.combine(&[entry("CSDB-games", "A/Triad/Listed", 5, "Listed", "Triad", 2026)]).unwrap();
    for (name, year) in [("Last Ninja", 1987), ("The Last Ninja", 1987), ("Commando", 1985)] { i.set_year(name, year, "System 3").unwrap() }
    let y = i.of_year(1987).unwrap();
    assert_eq!(y.demos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Old"]);
    assert_eq!(y.games.iter().map(|g| (g.maker.as_str(), g.versions.len())).collect::<Vec<_>>(), [("System 3", 2)]);
    // One known to be from another year isn't undated.
    assert_eq!(y.undated.iter().map(|g| g.versions[0].name.as_str()).collect::<Vec<_>>(), ["Mystery"]);
}

fn with_years() -> (tempfile::TempDir, Index) {
    let (d, i) = index(&[("CSDB-games", &[("Last Ninja", "A"), ("The Last Ninja", "B"), ("Commando", "A"), ("Commando", "B"), ("Commando", "C"), ("Lone", "A")])], &[]);
    let of = |year: i32, n: usize| (0..n).map(move |x| Copy { year, ..copy(&format!("{year}/G/Demo {year} {x}"), &format!("Demo {year} {x}"), "G") });
    i.replace("CSDB-demos-year", "1", &of(1988, 3).chain(of(1990, 4)).chain(of(1991, 2)).collect::<Vec<_>>()).unwrap();
    i.replace("CSDB-demos-rating-year-group", "1", &[Copy { year: 1988, ..copy("9/1988/G/Demo 1988 2", "Demo 1988 2", "G") }]).unwrap();
    i.combine(&[]).unwrap();
    for (g, y) in [("Commando", 1988), ("Lone", 1988), ("Last Ninja", 1987), ("The Last Ninja", 1987)] { i.set_year(g, y, "").unwrap() }
    (d, i)
}

#[test]
fn only_years_with_enough_for_a_disk_are_offered() {
    let (_d, i) = with_years();
    assert_eq!(i.look(&Query::OldYears).unwrap().years, [1990, 1988]);
}

#[test]
fn a_years_list_starts_with_its_best() {
    let (_d, i) = with_years();
    let list = |kind| { let f = i.look(&Query::From { year: 1988, kind, most: 200 }).unwrap(); (f.all_items, f.items.into_iter().map(|i| (i.release.name, i.versions)).collect::<Vec<_>>()) };
    let (all, items) = list(None);
    assert_eq!((all, items.len()), (5, 5));
    assert_eq!(items[..2], [("Commando".to_string(), 3), ("Demo 1988 2".to_string(), 1)]);
    assert_eq!(list(Some(Kind::Game)).1.len(), 2);
    i.replace("CSDB-graphics-year", "1", &[Copy { year: 1988, ..copy("1988/G/Face", "Face", "G") }]).unwrap();
    i.combine(&[]).unwrap();
    assert_eq!(list(Some(Kind::Graphics)).1, [("Face".to_string(), 1)]);
}

#[test]
fn every_spelling_of_a_game_is_among_its_versions() {
    let (_d, i) = with_years();
    let all = |name: &str| i.look(&Query::Title(name.into())).unwrap().items.len();
    assert_eq!((all("Last Ninja"), all("Commando +3")), (2, 3));
    // A line in a year's list opens as many as it says.
    let line = i.look(&Query::From { year: 1987, kind: None, most: 200 }).unwrap().items.remove(0);
    assert_eq!((line.versions, i.look(&Query::Versions(line.family)).unwrap().items.len()), (2, 2));
}
