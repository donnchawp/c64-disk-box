//! Pages about games, in the real window.
use super::{gamebase::{make, G}, view::*};
use crate::{csdb::set_contact, store::Store, view::{Do, Page, View}};
use slint::{ComponentHandle, Model};
use std::{fs, path::Path, rc::Rc};

const GAMES: [G; 4] = [
    G { id: 411, name: "Armalyte", year: 1988, publisher: "Thalamus", programmer: "Dan Phillips & John Kemp", musician: "Martin Walker", zip: r"a\ARMALYTE_00411_02.zip", shot: r"A\Armalyte.png", note: "Password is STAR", inside: &[], extras: &[("Cover", r"Cover\A\Armalyte.png"), ("Advert", r"Adverts\broken.jpg"), ("Manual", r"Docs\A\Armalyte.pdf")] },
    G { id: 20, name: "Kung Fu", year: 1985, publisher: "Game 2000", programmer: "", musician: "", zip: r"k\KUNGFU1_00020_01.zip", shot: r"K\Kung_Fu_v1.png", note: "", inside: &[], extras: &[] },
    G { id: 21, name: "Kung Fu", year: 1987, publisher: "Special", programmer: "", musician: "", zip: r"k\KUNGFU2_00021_01.zip", shot: r"K\Kung_Fu_v2.png", note: "", inside: &[], extras: &[] },
    G { id: 30, name: "Not Here", year: 1987, publisher: "Thalamus", programmer: "", musician: "", zip: r"n\NOTHERE_00030_01.zip", shot: "", note: "", inside: &[], extras: &[] },
];

/// Cracks of Armalyte and Kung Fu, GameBase's own copies, and GameBase itself.
fn with_games(use_it: bool) -> World {
    let w = World::new();
    fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"GAMEBase-games","absoluteInstallationPath":"GB64"}]"#).unwrap();
    for f in ["Games/A/AAAA - AZZZ/Armalyte/Triad/Armalyte +3/crack.d64", "Games/A/AAAA - AZZZ/Armalyte/Remember/Armalyte/other.d64", "Games/K/KAAA - KZZZ/Kung Fu/Ikari/Kung Fu/crack.d64",
        "GB64/A/AAAA - AZZZ/Armalyte/ARMALYTE.D64", "GB64/K/KAAA - KZZZ/Kung Fu/KUNGFU1.D64", "GB64/K/KAAA - KZZZ/Kung Fu/KUNGFU2.T64"] { super::touch(&w.at("lib"), f) }
    make(&w.at("GB"), &GAMES);
    for f in ["Screenshots/A/Armalyte.png", "Screenshots/K/Kung_Fu_v1.png", "Screenshots/K/Kung_Fu_v2.png", "Extras/Cover/A/Armalyte.png"] { picture(&w.at("GB").join(f)) }
    for f in ["Extras/Adverts/broken.jpg", "Extras/Docs/A/Armalyte.pdf"] { super::touch(&w.at("GB"), f) }
    if use_it { w.store().put("settings", "gamebase", &w.at("GB")).unwrap() }
    w
}
/// Red, where CSDb's are black.
fn picture(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])).save(p).unwrap()
}
fn is_red(i: &slint::Image) -> bool { i.to_rgba8().is_some_and(|b| b.as_slice()[0].r == 255) }

/// The search result for a group's version of a game, once it has been matched.
fn of_group(s: &Stage, v: &View, game: &str, group: &str) -> slint::SharedString {
    typed(v, game);
    s.until("the search", || v.window.get_page() == Page::Found && v.window.get_found_lines().iter().any(|l| l.tile.name.contains(game)));
    v.window.global::<Do>().invoke_open_group(group.into());
    let there = || group_lines(v).iter().find(|l| l.tile.group == group && l.tile.page).map(|l| l.tile.key);
    s.until("the group's version", || there().is_some());
    there().unwrap()
}
fn open(s: &Stage, v: &View, key: &str) {
    v.window.global::<Do>().invoke_open_game(key.into());
    s.until("the page", || v.window.get_page() == Page::Game);
}
fn running(v: &View) -> String { v.window.get_file_name().to_lowercase() }
fn started(s: &Stage, w: &World) -> Rc<View> {
    let v = w.open(Csdb::default());
    s.until("first disk", || !shown(&v).is_empty());
    v
}

#[test]
fn a_games_name_opens_its_page_and_its_picture_still_runs_it() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        let key = of_group(s, &v, "Armalyte", "Triad");
        v.window.global::<Do>().invoke_run(key.clone());
        assert_eq!((v.window.get_page(), running(&v).as_str()), (Page::Group, "crack.d64"));
        v.window.invoke_close_vice();
        open(s, &v, &key);
        let g = v.window.get_game();
        assert_eq!((g.name.as_str(), g.publisher.as_str(), g.about.as_str(), g.notes.as_str()), ("Armalyte", "Thalamus", "1988, Shoot'em Up, 1 or 2 players, together, Joystick in port 2", "Password is STAR"));
        assert_eq!(v.window.get_game_papers().iter().collect::<Vec<_>>(), ["Manual"]);
        // Pictures that can't be read are left out.
        let scans = |m: slint::ModelRc<crate::view::Scan>| m.iter().map(|x| (x.label.to_string(), x.ready)).collect::<Vec<_>>();
        s.until("the pictures", || scans(v.window.get_game_shots()) == [(String::new(), true)] && scans(v.window.get_game_extras()) == [("Cover".to_string(), true)]);
        // Run and the star are for the version that was clicked.
        v.window.invoke_run_game();
        assert_eq!(running(&v), "crack.d64");
        v.window.global::<Do>().invoke_star(v.window.get_game().key);
        assert!(v.window.get_game().starred && w.store().has("starred release", &key));
        v.close();
    })
}

#[test]
fn a_row_for_several_versions_opens_the_page_with_all_of_them() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        typed(&v, "armalyte");
        let row = || v.window.get_found_lines().iter().find(|l| l.tile.versions == 3 && l.tile.page).map(|l| l.tile.key);
        s.until("a row for all three", || row().is_some());
        v.window.global::<Do>().invoke_run(row().unwrap());
        s.until("the page", || v.window.get_page() == Page::Game);
        assert_eq!(v.window.get_game_lines().iter().map(|l| l.tile.group.to_string()).collect::<Vec<_>>(), ["", "Remember", "Triad"]);
        // Nobody chose a version, so it is GameBase's.
        v.window.invoke_run_game();
        assert_eq!(running(&v), "armalyte.d64");
        v.window.global::<Do>().invoke_run(v.window.get_game_lines().row_data(2).unwrap().tile.key);
        assert_eq!(running(&v), "crack.d64");
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Found);
        v.close();
    })
}

#[test]
fn a_crack_that_could_be_several_games_asks_once_and_shows_no_picture_until_then() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        let key = of_group(s, &v, "Kung Fu", "Ikari");
        let tile = |v: &View| group_lines(v).iter().map(|l| l.tile).find(|t| t.key == key).unwrap();
        s.run(600);
        assert!(!tile(&v).has_image);
        open(s, &v, &key);
        assert!(v.window.get_game_asking());
        assert_eq!(v.window.get_game_choices().iter().map(|c| (c.id, c.about.to_string())).collect::<Vec<_>>(), [(20, "Game 2000, 1985".to_string()), (21, "Special, 1987".to_string())]);
        v.window.invoke_choose_game(21);
        s.until("the page", || !v.window.get_game_asking());
        assert_eq!(v.window.get_game().publisher, "Special");
        v.window.invoke_run_game();
        assert_eq!(running(&v), "crack.d64");
        v.window.invoke_close_vice();
        v.window.invoke_back();
        s.until("its picture", || tile(&v).has_image);
        v.close();
        drop(v);
        // It is remembered, but can be changed.
        let v = started(s, &w);
        let key = of_group(s, &v, "Kung Fu", "Ikari");
        open(s, &v, &key);
        assert!(!v.window.get_game_asking() && v.window.get_game().can_change);
        v.window.invoke_not_this_game();
        s.until("the list", || v.window.get_game_asking());
        v.window.invoke_choose_game(0);
        assert_eq!(v.window.get_page(), Page::Group);
        let tile = |v: &View| group_lines(v).iter().map(|l| l.tile).find(|t| t.key == key).unwrap();
        s.until("no picture", || !tile(&v).has_image);
        v.close();
    })
}

#[test]
fn a_game_that_shares_its_folder_runs_its_own_file() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        typed(&v, "Special");
        let row = || v.window.get_found_lines().iter().find(|l| l.kind == "Published by Special").map(|l| l.tile);
        s.until("the game", || row().is_some_and(|t| t.page));
        v.window.global::<Do>().invoke_run(row().unwrap().key);
        assert_eq!(running(&v), "kungfu2.t64");
        v.window.invoke_close_vice();
        // The row says which game it is, so there is nothing to ask.
        open(s, &v, &row().unwrap().key);
        assert!(!v.window.get_game_asking());
        v.window.invoke_run_game();
        assert_eq!(running(&v), "kungfu2.t64");
        v.window.invoke_close_vice();
        // The same from the list of versions, where it comes first.
        let first = v.window.get_game_lines().row_data(0).unwrap().tile.key;
        v.window.global::<Do>().invoke_run(first.clone());
        assert_eq!(running(&v), "kungfu2.t64");
        v.window.invoke_close_vice();
        // And from the longer list of them.
        v.window.invoke_all_game_versions();
        assert_eq!(v.window.get_page(), Page::Versions);
        v.window.global::<Do>().invoke_run(first);
        assert_eq!(running(&v), "kungfu2.t64");
        v.close();
    })
}

#[test]
fn csdbs_picture_comes_before_gamebases() {
    on_stage(|s| {
        let w = with_games(true);
        set_contact(&w.store(), "me@example.org").unwrap();
        w.store().add(&crate::capture::Captured { version: "5.0.0".into(), collection: "CSDB-games".into(), seen: "2025-01-01".into(), entries: vec![super::entry("CSDB-games", "A/AAAA - AZZZ/Armalyte/Triad/Armalyte +3", 77, "Armalyte +3", "Triad", 1988)] }).unwrap();
        let v = started(s, &w);
        let tile = |v: &View, group: &str| group_lines(v).iter().map(|l| l.tile).find(|t| t.group == group);
        of_group(s, &v, "Armalyte", "Remember");
        s.until("GameBase's", || tile(&v, "Remember").is_some_and(|t| t.has_image && is_red(&t.image)));
        of_group(s, &v, "Armalyte", "Triad");
        s.until("CSDb's", || tile(&v, "Triad").is_some_and(|t| t.has_image && !is_red(&t.image)));
        v.close();
    })
}

#[test]
fn a_page_opens_without_gamebases_drive() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        let key = of_group(s, &v, "Armalyte", "Triad");
        once_free(|| fs::rename(w.at("GB"), w.at("away")));
        open(s, &v, &key);
        let g = v.window.get_game();
        assert!(g.unplugged && g.notes == "Password is STAR");
        assert_eq!((v.window.get_game_shots().row_count(), v.window.get_game_papers().row_count()), (0, 0));
        v.close();
    })
}

#[test]
fn choosing_the_folder_adds_pages_and_removing_it_takes_them_away() {
    on_stage(|s| {
        let w = with_games(false);
        let v = started(s, &w);
        v.use_gamebase(&w.at("lib"));
        assert!(!v.window.get_gamebase_note().is_empty() && !v.window.get_gamebase_used());
        v.use_gamebase(&w.at("GB"));
        assert!(v.window.get_gamebase_used());
        let key = of_group(s, &v, "Armalyte", "Triad");
        let tile = |v: &View| group_lines(v).iter().map(|l| l.tile).find(|t| t.key == key).unwrap();
        s.until("its picture", || tile(&v).has_image && v.window.get_gamebase_note().is_empty());
        // Choosing it again finds nothing new, and must not look as if it never finishes.
        v.use_gamebase(&w.at("GB"));
        s.until("nothing to say", || v.window.get_gamebase_note().is_empty());
        open(s, &v, &key);
        v.window.invoke_open_settings();
        v.window.invoke_remove_gamebase();
        // The page that was open has gone too.
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Group);
        assert!(!tile(&v).page && !tile(&v).has_image);
        assert!(!Store::has(&w.store(), "settings", "gamebase"));
        typed(&v, "thalamus");
        s.until("nothing by Thalamus", || v.window.get_found_summary().contains("Nothing"));
        v.close();
    })
}

#[test]
fn a_maker_leads_to_their_games_and_a_related_game_leads_back() {
    on_stage(|s| {
        let w = with_games(true);
        // Armalyte came after Kung Fu, for the sake of this test.
        let c = rusqlite::Connection::open(w.at("GB/GBC.sqlitedb")).unwrap();
        c.execute("UPDATE Games SET Prequel = 20, Sequel = 30 WHERE GA_Id = 411", []).unwrap();
        drop(c);
        let v = started(s, &w);
        let key = of_group(s, &v, "Armalyte", "Triad");
        open(s, &v, &key);
        // One that isn't in the library is left out.
        assert_eq!(v.window.get_game_near().iter().map(|n| n.id).collect::<Vec<_>>(), [20]);
        v.window.set_game_scroll(-300.0);
        v.window.invoke_open_near(20);
        s.until("the other game", || v.window.get_game().name == "Kung Fu");
        // It starts at its top, however far down the last one was.
        s.until("its top", || v.window.get_game_scroll() == 0.0);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), v.window.get_game().name.as_str(), v.window.get_game_scroll()), (Page::Game, "Armalyte", -300.0));
        v.window.invoke_run_game();
        assert_eq!(running(&v), "crack.d64");
        v.window.invoke_find_maker("John Kemp".into());
        s.until("what they made", || v.window.get_page() == Page::Group && group_lines(&v).iter().any(|l| l.kind == "Code by Dan Phillips & John Kemp"));
        // The page and the search before it are still there.
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), v.window.get_game().name.as_str(), v.window.get_shelf_search().as_str()), (Page::Game, "Armalyte", "Armalyte"));
        v.close();
    })
}

#[test]
fn a_gamebase_that_cannot_be_read_says_so() {
    on_stage(|s| {
        let w = with_games(false);
        // Another version of GameBase might keep things differently.
        rusqlite::Connection::open(w.at("GB/GBC.sqlitedb")).unwrap().execute_batch("ALTER TABLE Games DROP COLUMN Control").unwrap();
        let v = started(s, &w);
        v.use_gamebase(&w.at("GB"));
        s.until("the problem", || v.window.get_gamebase_note().contains("couldn't be read"));
        v.close();
    })
}

#[test]
fn games_to_choose_from_never_look_the_same_if_gamebase_knows_a_difference() {
    on_stage(|s| {
        for (change, says) in [
            // As with Elite, which has an English and a German version.
            ("UPDATE Games SET LA_Id = GA_Id; INSERT INTO Languages VALUES(20, 'English'), (21, 'German')", ["Special, 1987, English", "Special, 1987, German"]),
            ("UPDATE Programmers SET Programmer = 'Ann' WHERE PR_Id = 20; UPDATE Programmers SET Programmer = 'Bob' WHERE PR_Id = 21", ["Special, 1987, Ann", "Special, 1987, Bob"]),
            ("UPDATE Games SET V_Comment = 'Disk' WHERE GA_Id = 20", ["Special, 1987, Disk", "Special, 1987"]),
        ] {
            let w = with_games(true);
            let c = rusqlite::Connection::open(w.at("GB/GBC.sqlitedb")).unwrap();
            c.execute_batch(&format!("UPDATE Games SET PU_Id = 21, YE_Id = 21 WHERE GA_Id = 20; {change}")).unwrap();
            drop(c);
            let v = started(s, &w);
            let key = of_group(s, &v, "Kung Fu", "Ikari");
            open(s, &v, &key);
            assert_eq!(v.window.get_game_choices().iter().map(|c| c.about.to_string()).collect::<Vec<_>>(), says);
            v.close();
        }
    })
}

fn line(v: &View, of: impl Fn(&crate::view::Line) -> bool) -> Option<crate::view::Line> { v.window.get_found_lines().iter().find(|l| of(l)) }

#[test]
fn a_result_shows_what_gamebase_has_and_a_cover_opens_large() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        typed(&v, "armalyte");
        let row = || line(&v, |l| l.tile.versions == 3);
        s.until("its pictures", || row().is_some_and(|l| l.tile.has_image && l.covers.row_count() == 1));
        assert_eq!((row().unwrap().about.as_str(), row().unwrap().big), ("Thalamus, 1988, Shoot'em Up", true));
        // The advert can't be read, so only the cover is there.
        assert_eq!(row().unwrap().covers.row_data(0).unwrap().label, "Cover");
        v.window.global::<Do>().invoke_look(row().unwrap().tile.key, 0);
        assert!(v.window.get_looking() && v.window.get_large().label == "Cover");
        assert_eq!(v.window.get_page(), Page::Found);
        v.window.invoke_stop_looking();
        v.close();
    })
}

#[test]
fn a_result_that_could_be_several_games_shows_them_and_opens_the_one_clicked() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        typed(&v, "kung fu");
        let row = || line(&v, |l| l.tile.name == "Kung Fu" && l.games.row_count() == 2);
        s.until("both games", || row().is_some_and(|l| l.games.iter().all(|g| g.ready)));
        let l = row().unwrap();
        assert_eq!(l.games.iter().map(|g| (g.id, g.about.to_string())).collect::<Vec<_>>(), [(20, "Game 2000, 1985".to_string()), (21, "Special, 1987".to_string())]);
        // It isn't known which is right, so neither stands for it.
        assert!(!l.tile.has_image && l.about.is_empty() && l.covers.row_count() == 0);
        v.window.global::<Do>().invoke_open_one(l.tile.key, 21);
        s.until("the page", || v.window.get_page() == Page::Game);
        assert!(!v.window.get_game_asking() && v.window.get_game().publisher == "Special");
        v.close();
    })
}

#[test]
fn a_result_with_nothing_to_show_stays_short() {
    on_stage(|s| {
        let w = with_games(true);
        super::touch(&w.at("lib"), "Games/Z/ZAAA - ZZZZ/Zzz Unknown/Triad/Zzz Unknown/a.d64");
        let v = started(s, &w);
        typed(&v, "zzz unknown");
        // Until it is known, a game's row leaves room for a picture.
        s.until("a short row", || line(&v, |l| l.tile.name == "Zzz Unknown" && !l.big).is_some());
        v.window.invoke_remove_gamebase();
        typed(&v, "armalyte");
        s.until("rows as they were", || line(&v, |l| l.tile.name == "Armalyte").is_some_and(|l| !l.big && l.about.is_empty() && l.covers.row_count() == 0));
        v.close();
    })
}

#[test]
fn two_games_with_one_title_in_a_makers_list_each_open_and_run_as_themselves() {
    on_stage(|s| {
        let w = with_games(true);
        rusqlite::Connection::open(w.at("GB/GBC.sqlitedb")).unwrap().execute_batch("UPDATE Games SET PU_Id = 21 WHERE GA_Id = 20").unwrap();
        let v = started(s, &w);
        typed(&v, "special");
        let rows = || v.window.get_found_lines().iter().filter(|l| l.kind == "Published by Special").map(|l| l.tile.key).collect::<Vec<_>>();
        s.until("both", || rows().len() == 2);
        for (key, file) in rows().into_iter().zip(["kungfu1.d64", "kungfu2.t64"]) {
            v.window.global::<Do>().invoke_run(key.clone());
            assert_eq!(running(&v), file);
            v.window.invoke_close_vice();
            v.window.global::<Do>().invoke_star(key.clone());
            assert!(v.window.get_found_lines().iter().any(|l| l.tile.key == key && l.tile.starred));
            v.window.global::<Do>().invoke_star(key.clone());
            open(s, &v, &key);
            v.window.invoke_run_game();
            assert_eq!(running(&v), file);
            v.window.invoke_close_vice();
            v.window.invoke_back();
        }
        v.close();
    })
}

#[test]
fn a_page_that_is_late_does_not_replace_what_was_opened_since() {
    on_stage(|s| {
        let w = with_games(true);
        let v = started(s, &w);
        let key = of_group(s, &v, "Armalyte", "Triad");
        v.window.global::<Do>().invoke_open_game(key.clone());
        v.window.invoke_open_settings();
        s.run(400);
        assert_eq!(v.window.get_page(), Page::Settings);
        v.window.invoke_back();
        v.window.global::<Do>().invoke_open_game(key);
        v.window.invoke_remove_gamebase();
        s.run(400);
        assert_eq!(v.window.get_page(), Page::Group);
        v.close();
    })
}

#[test]
fn a_game_on_an_old_disk_runs_and_opens_as_itself_and_not_as_its_namesake() {
    on_stage(|s| {
        let w = with_games(true);
        fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"GAMEBase-games","absoluteInstallationPath":"GB64"},{"name":"CSDB-demos-year","absoluteInstallationPath":"Demos"}]"#).unwrap();
        for year in [1985, 1987] { for n in 0..3 { super::touch(&w.at("lib/Demos"), &format!("{year}/Crew {n}/Demo {year} {n}/a.d64")) } }
        let v = started(s, &w);
        s.until("GameBase", || crate::index::Index::look_at(&w.place().index()).is_ok_and(|i| i.of_year(1987).is_ok_and(|y| !y.games.is_empty() && y.demos.len() == 3)));
        for (year, file, by) in [(1985, "kungfu1.d64", "Game 2000"), (1987, "kungfu2.t64", "Special")] {
            v.window.invoke_open_old();
            // GameBase knows the years, so nobody has to install HVSC for them.
            s.until("no advice", || v.window.get_old_summary().is_empty());
            v.window.invoke_make_old(year);
            let pick = || v.window.get_picks().iter().find(|p| p.name == "Kung Fu" && p.page);
            s.until("a disk", || v.window.get_page() == Page::Mixed && v.window.get_old_year() == year && pick().is_some());
            let key = pick().unwrap().key;
            assert_eq!(pick().unwrap().reason, format!("{year} {by}"));
            v.window.global::<Do>().invoke_run(key.clone());
            assert_eq!(running(&v), file);
            v.window.global::<Do>().invoke_run_with(key.clone(), "".into());
            assert_eq!(running(&v), file);
            v.window.invoke_close_vice();
            v.window.global::<Do>().invoke_star(key.clone());
            assert!(pick().unwrap().starred);
            v.window.global::<Do>().invoke_star(key.clone());
            open(s, &v, &key);
            assert_eq!(v.window.get_game().publisher, by);
            v.window.invoke_run_game();
            assert_eq!(running(&v), file);
            v.window.invoke_close_vice();
            v.window.invoke_back();
        }
        v.close();
    })
}

#[test]
fn two_games_with_one_title_from_one_year_are_both_in_its_list_and_run_as_themselves() {
    on_stage(|s| {
        let w = with_games(true);
        rusqlite::Connection::open(w.at("GB/GBC.sqlitedb")).unwrap().execute_batch("UPDATE Years SET Year = 1985 WHERE YE_Id IN (20, 21)").unwrap();
        fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"GAMEBase-games","absoluteInstallationPath":"GB64"},{"name":"CSDB-demos-year","absoluteInstallationPath":"Demos"}]"#).unwrap();
        for n in 0..3 { super::touch(&w.at("lib/Demos"), &format!("1985/Crew {n}/Demo {n}/a.d64")) }
        let v = started(s, &w);
        s.until("GameBase", || crate::index::Index::look_at(&w.place().index()).is_ok_and(|i| i.of_year(1985).is_ok_and(|y| !y.games.is_empty() && y.demos.len() == 3)));
        v.window.invoke_open_old();
        v.window.invoke_make_old(1985);
        s.until("a disk", || v.window.get_page() == Page::Mixed && v.window.get_old_year() == 1985);
        v.window.invoke_open_box_page();
        let twins = || group_lines(&v).iter().filter(|l| l.tile.name == "Kung Fu").map(|l| l.tile.key).collect::<Vec<_>>();
        s.until("both", || twins().len() == 2);
        let mut ran = vec![];
        for key in twins() {
            v.window.global::<Do>().invoke_run(key);
            ran.push(running(&v));
            v.window.invoke_close_vice();
        }
        ran.sort();
        assert_eq!(ran, ["kungfu1.d64", "kungfu2.t64"]);
        v.close();
    })
}

#[test]
fn a_list_stays_where_it_was_while_something_in_it_is_looked_at() {
    on_stage(|s| {
        let w = with_games(true);
        fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"GAMEBase-games","absoluteInstallationPath":"GB64"},{"name":"CSDB-demos-year","absoluteInstallationPath":"Demos"}]"#).unwrap();
        for n in 0..60 { super::touch(&w.at("lib/Demos"), &format!("1988/Crew {n}/Demo {n}/a.d64")) }
        let v = w.open(Csdb::default());
        let lines = || group_lines(&v).iter().collect::<Vec<_>>();
        s.until("the first disk", || !shown(&v).is_empty());
        s.until("the games", || { v.window.invoke_open_old(); v.window.invoke_browse_year(1988); s.run(100); lines().iter().any(|l| l.tile.name == "Armalyte") });
        s.run(1500);
        let scroll = |by: f32| v.window.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled { position: slint::LogicalPosition::new(700.0, 500.0), delta_x: 0.0, delta_y: by });
        let top = s.picture();
        for _ in 0..10 { scroll(-120.0); s.run(30) }
        // The row under the pointer is lit.
        v.window.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
        s.run(300);
        let there = s.picture();
        assert!(there != top, "it didn't scroll");
        let game = lines().iter().find(|l| l.tile.name == "Armalyte").unwrap().tile.key.clone();
        v.window.global::<Do>().invoke_open_game(game);
        s.until("the page", || v.window.get_page() == Page::Game);
        s.run(300);
        v.window.invoke_back();
        s.run(500);
        let back = s.picture();
        assert!(back == there, "a game's page lost its place");
        v.window.global::<Do>().invoke_open_group("Crew 30".into());
        s.run(500);
        v.window.invoke_back();
        s.run(800);
        let back = s.picture();
        assert!(back == there, "a group lost its place");
        // Two lists deep, from a game's page.
        let game = lines().iter().find(|l| l.tile.name == "Armalyte").unwrap().tile.key.clone();
        open(s, &v, &game);
        v.window.invoke_find_maker("Thalamus".into());
        s.until("what they made", || v.window.get_page() == Page::Group && lines().len() == 1);
        v.window.global::<Do>().invoke_open_group("Crew 30".into());
        s.until("the group's", || lines().iter().any(|l| l.tile.name == "Demo 30"));
        for page in [Page::Group, Page::Game, Page::Group] { v.window.invoke_back(); assert_eq!(v.window.get_page(), page); s.run(200) }
        s.run(300);
        assert!(s.picture() == there, "a maker's games lost its place");
        v.close();
    })
}
