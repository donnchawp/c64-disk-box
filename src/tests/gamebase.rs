use super::touch;
use crate::{gamebase::{self, *}, index::{Index, Query}, library::Library, matching::{self, Chosen, Matched}, model::{Kind, Release}};
use rusqlite::{params, Connection};
use std::{fs, io::Write, path::{Path, PathBuf}};

/// A game in a made-up GameBase.
#[derive(Clone, Default)]
pub struct G { pub id: u32, pub name: &'static str, pub year: i32, pub publisher: &'static str, pub programmer: &'static str, pub musician: &'static str, pub zip: &'static str, pub shot: &'static str, pub note: &'static str, pub inside: &'static [(&'static str, &'static str)], pub extras: &'static [(&'static str, &'static str)] }

/// Written as GameBase writes it: names in tables of their own, and text that isn't UTF-8.
pub fn make(dir: &Path, games: &[G]) {
    for d in ["Screenshots", "Games", "Extras"] { fs::create_dir_all(dir.join(d)).unwrap() }
    let _ = fs::remove_file(dir.join("GBC.sqlitedb"));
    let c = Connection::open(dir.join("GBC.sqlitedb")).unwrap();
    c.execute_batch("CREATE TABLE Games(GA_Id INTEGER, Name Text, YE_Id INTEGER, Filename TEXT, ScrnshotFilename TEXT, MU_Id INTEGER, GE_Id INTEGER, PU_Id INTEGER, PR_Id INTEGER, AR_Id INTEGER, LA_Id INTEGER, V_PalNTSC INTEGER, PlayersFrom INTEGER, PlayersTo INTEGER, PlayersSim INTEGER, MemoText TEXT, Prequel INTEGER, Sequel INTEGER, Related INTEGER, Control INTEGER, Comment Text, V_Comment Text);
        CREATE TABLE Years(YE_Id INTEGER, Year INTEGER); CREATE TABLE Publishers(PU_Id INTEGER, Publisher Text); CREATE TABLE Programmers(PR_Id INTEGER, Programmer Text);
        CREATE TABLE Musicians(MU_Id INTEGER, Musician Text); CREATE TABLE Artists(AR_Id INTEGER, Artist Text); CREATE TABLE Languages(LA_Id INTEGER, Language Text);
        CREATE TABLE Genres(GE_Id INTEGER, PG_Id INTEGER, Genre Text); CREATE TABLE PGenres(PG_Id INTEGER, ParentGenre Text); INSERT INTO Genres VALUES(1, 1, 'Miscellaneous'); INSERT INTO PGenres VALUES(1, 'Shoot''em Up');
        CREATE TABLE Extras(GA_Id INTEGER, DisplayOrder INTEGER, Name Text, Path TEXT);").unwrap();
    let text = |s: &str| s.chars().map(|c| c as u8).collect::<Vec<u8>>();
    for g in games {
        c.execute("INSERT INTO Games VALUES(?1, CAST(?2 AS TEXT), ?1, ?3, ?4, ?1, 1, ?1, ?1, 0, 0, 0, 1, 2, 1, CAST(?5 AS TEXT), 0, 0, 0, 0, '', '')", params![g.id, text(g.name), g.zip, g.shot, text(g.note)]).unwrap();
        c.execute("INSERT INTO Years VALUES(?, ?)", params![g.id, g.year]).unwrap();
        for (t, name) in [("Publishers", g.publisher), ("Programmers", g.programmer), ("Musicians", g.musician)] { c.execute(&format!("INSERT INTO {t} VALUES(?, CAST(? AS TEXT))"), params![g.id, text(name)]).unwrap(); }
        for (n, (name, path)) in g.extras.iter().enumerate() { c.execute("INSERT INTO Extras VALUES(?, ?, ?, ?)", params![g.id, n as i64, name, path]).unwrap(); }
        if !g.inside.is_empty() {
            let zip = dir.join("Games").join(g.zip.replace('\\', "/"));
            fs::create_dir_all(zip.parent().unwrap()).unwrap();
            let mut z = zip::ZipWriter::new(fs::File::create(zip).unwrap());
            for (name, says) in g.inside { z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(says.as_bytes()).unwrap() }
            z.finish().unwrap();
        }
    }
}

/// A library with GameBase's games and CSDb's cracks, and GameBase itself.
struct World(tempfile::TempDir);
impl World {
    fn new(games: &[G], files: &[(&str, &str)]) -> World {
        let w = World(tempfile::tempdir().unwrap());
        make(&w.at("GB"), games);
        fs::create_dir_all(w.at("lib")).unwrap();
        for (f, says) in files { touch(&w.at("lib"), f); fs::write(w.at("lib").join(f), says).unwrap() }
        w
    }
    fn at(&self, p: &str) -> PathBuf { self.0.path().join(p) }
    fn library(&self) -> Library { Library { root: self.at("lib"), folders: [("GAMEBase-games", "GB"), ("CSDB-games", "CSDB")].map(|(a, b)| (a.to_string(), b.to_string())).into() } }
    /// Everything read and matched.
    fn index(&self) -> Index {
        let (i, lib) = (Index::open(&self.at("library.db")).unwrap(), self.library());
        for c in ["GAMEBase-games", "CSDB-games"].into_iter().filter(|c| lib.root.join(&lib.folders[*c]).is_dir()) { i.replace(c, "1", &crate::folders::read(&lib, c, &|| false).unwrap()).unwrap() }
        i.combine(&[]).unwrap();
        gamebase::read(&self.at("GB"), &i, &|| false).unwrap();
        matching::find(&i, &lib, &self.at("GB"), &|| false).unwrap();
        i
    }
}
fn release(i: &Index, collection: &str, name: &str) -> Release {
    i.look(&Query::Text { text: name.into(), kind: Some(Kind::Game) }).unwrap().items.into_iter().flat_map(|x| i.look(&Query::Versions(x.family)).unwrap().items).map(|x| x.release)
        .find(|r| r.name == name && r.entries[0].collection == collection).unwrap()
}
fn ids(m: Option<Matched>) -> (bool, Vec<u32>) { match m { Some(Matched::One { id, .. }) => (true, vec![id]), Some(Matched::Several { ids, .. }) => (false, ids), None => (false, vec![]) } }

#[test]
fn accents_survive_and_an_unknown_year_is_not_a_number() {
    let w = World::new(&[G { id: 1, name: "Hölzchen", year: 9992, publisher: "Édition ½", note: "Größe", ..Default::default() }, G { id: 2, name: "Elite", year: 1985, publisher: "(Unknown)", ..Default::default() }], &[]);
    let i = w.index();
    let g = i.game(1).unwrap();
    assert_eq!((g.name.as_str(), g.publisher.as_str(), g.notes.as_str(), g.year), ("Hölzchen", "Édition ½", "Größe", 0));
    let g = i.game(2).unwrap();
    assert_eq!((g.year, g.publisher.as_str()), (1985, ""));
}

#[test]
fn a_folder_without_gamebase_in_it_is_refused() {
    let w = World::new(&[], &[]);
    assert!(check(&w.at("GB")).is_ok());
    fs::remove_dir(w.at("GB/Screenshots")).unwrap();
    assert!(check(&w.at("GB")).unwrap_err().to_string().contains("Screenshots"));
    fs::create_dir(w.at("GB/Screenshots")).unwrap();
    fs::write(w.at("GB/GBC.sqlitedb"), "something else").unwrap();
    assert!(check(&w.at("GB")).is_err());
    assert!(check(&w.at("lib")).is_err());
}

#[test]
fn nothing_outside_the_folder_or_of_an_unknown_kind_is_opened() {
    let there = |p: &str| Look::of(p);
    assert_eq!(there(r"Cover\A\Armalyte.jpg"), Some(Look::Picture("Cover/A/Armalyte.jpg".into())));
    assert_eq!(there(r"Docs\A\Armalyte.PDF"), Some(Look::Document("Docs/A/Armalyte.PDF".into())));
    assert_eq!(there("http://example.org/a"), Some(Look::Link("http://example.org/a".into())));
    assert_eq!(there("www.example.org/a"), Some(Look::Link("https://www.example.org/a".into())));
    for bad in [r"..\secret.pdf", r"Docs\..\..\secret.pdf", "/etc/a.pdf", r"Docs\a.sh", r"Docs\a.exe", r"Docs\a.app", r"Disks\A\Armalyte.zip", "file:///etc/a.pdf", "javascript:a.pdf", ""] { assert_eq!(there(bad), None, "{bad}") }
}

const TWO: [G; 3] = [
    G { id: 14, name: "Kung Fu", year: 1986, publisher: "Load'N'Run", programmer: "", musician: "", zip: r"k\KUNGFU1_00014_01.zip", shot: r"K\Kung_Fu_v1.png", note: "", inside: &[("KUNGFU1.T64", "one")], extras: &[] },
    G { id: 20, name: "Kung Fu", year: 1985, publisher: "Game 2000", programmer: "", musician: "", zip: r"k\KUNGFU2_00020_01.zip", shot: r"K\Kung_Fu_v2.png", note: "", inside: &[("KUNGFU2.D64", "two")], extras: &[] },
    G { id: 30, name: "Armalyte, The", year: 1988, publisher: "Thalamus", programmer: "Dan Phillips & John Kemp", musician: "Martin Walker", zip: r"a\ARMALYTE_00030_01.zip", shot: r"A\Armalyte.png", note: "", inside: &[("ARMALYTE.D64", "arm")], extras: &[] },
];

#[test]
fn a_file_name_that_fits_one_game_matches_it() {
    let w = World::new(&TWO, &[("GB/A/AAAA - AZZZ/Something Else/ARMALYTE.D64", "arm"), ("GB/K/KAAA - KZZZ/Kung Fu/KUNGFU1.T64", "one"), ("GB/K/KAAA - KZZZ/Kung Fu/KUNGFU2.D64", "two")]);
    let i = w.index();
    assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Something Else"), false, None)), (true, vec![30]));
    // Assembly64 puts games with one name in one folder, so each file has its own game.
    assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Kung Fu"), false, None)), (false, vec![14, 20]));
    assert_eq!(i.game_files(20).unwrap(), [("Kung Fu".to_string(), "KUNGFU2.D64".to_string())]);
}

#[test]
fn a_file_name_that_fits_several_games_is_settled_by_the_title() {
    let games = [G { id: 1, name: "Moves", zip: r"m\MOVES_00001_01.zip", ..Default::default() }, G { id: 2, name: "Navy Moves", zip: r"m\MOVES_00002_01.zip", ..Default::default() }];
    let w = World::new(&games, &[("GB/N/NAAA - NZZZ/Navy Moves/MOVES.D64", "x")]);
    let i = w.index();
    assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Navy Moves"), false, None)), (true, vec![2]));
}

#[test]
fn and_then_by_what_is_in_the_file() {
    let games = [G { id: 1, name: "Navy Moves", zip: r"m\MOVES_00001_01.zip", inside: &[("MOVES.D64", "aaa")], ..Default::default() }, G { id: 2, name: "Navy Moves", zip: r"m\MOVES_00002_01.zip", inside: &[("MOVES.D64", "bbb")], ..Default::default() }];
    let w = World::new(&games, &[("GB/N/NAAA - NZZZ/Navy Moves/MOVES.D64", "bbb")]);
    let i = w.index();
    assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Navy Moves"), false, None)), (true, vec![2]));
    // Something else entirely could be either.
    let w = World::new(&games, &[("GB/N/NAAA - NZZZ/Navy Moves/MOVES.D64", "ccc")]);
    let i = w.index();
    assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Navy Moves"), false, None)), (false, vec![1, 2]));
}

#[test]
fn a_crack_is_matched_by_its_title_and_a_shared_title_waits_for_a_choice() {
    let w = World::new(&TWO, &[("CSDB/A/AAAA - AZZZ/The Armalyte +5/Triad/Armalyte/a.d64", "x"), ("CSDB/K/KAAA - KZZZ/Kung Fu/Triad/Kung Fu/a.d64", "x")]);
    let i = w.index();
    let r = |n: &str| i.look(&Query::Text { text: n.into(), kind: None }).unwrap().items.remove(0).release;
    assert_eq!(ids(i.matched(&r("armalyte"), false, None)), (true, vec![30]));
    let kung = r("kung fu");
    assert_eq!(ids(i.matched(&kung, false, None)), (false, vec![14, 20]));
    assert_eq!(ids(i.matched(&kung, false, Some(&Chosen { id: 20, name: "Kung Fu".into() }))), (true, vec![20]));
    // "None of these" can be thought better of.
    assert_eq!(ids(i.matched(&kung, false, Some(&Chosen::default()))), (false, vec![14, 20]));
}

#[test]
fn a_preview_and_the_finished_game_are_told_apart_by_name() {
    let games = [G { id: 1, name: "Ninja, The", ..Default::default() }, G { id: 2, name: "Ninja, The [Preview]", ..Default::default() }];
    let w = World::new(&games, &[("CSDB/N/NAAA - NZZZ/The Ninja/Triad/The Ninja +2/a.d64", "x"), ("CSDB/N/NAAA - NZZZ/The Ninja/Remember/The Ninja Preview/a.d64", "x")]);
    let i = w.index();
    let r = |group: &str| i.look(&Query::Group { name: group.into(), kind: None }).unwrap().items.remove(0).release;
    assert_eq!((ids(i.matched(&r("Triad"), false, None)), ids(i.matched(&r("Remember"), false, None))), ((true, vec![1]), (true, vec![2])));
}

#[test]
fn a_choice_is_asked_for_again_if_its_number_now_means_another_game() {
    let w = World::new(&TWO, &[("CSDB/A/AAAA - AZZZ/Armalyte/Triad/Armalyte/a.d64", "x")]);
    let i = w.index();
    let r = i.look(&Query::Text { text: "armalyte".into(), kind: None }).unwrap().items.remove(0).release;
    assert_eq!(ids(i.matched(&r, false, Some(&Chosen { id: 14, name: "Some Other Name".into() }))), (false, vec![30]));
}

#[test]
fn searching_for_who_made_or_published_a_game_finds_it() {
    let w = World::new(&TWO, &[("CSDB/A/AAAA - AZZZ/Armalyte/Triad/Armalyte/a.d64", "x"), ("CSDB/A/AAAA - AZZZ/Armalyte/Remember/Armalyte +3/a.d64", "x"), ("CSDB/T/TAAA - TZZZ/Thalamus Tribute/Triad/Thalamus Tribute/a.d64", "x")]);
    let i = w.index();
    let look = |t: &str| i.look(&Query::Text { text: t.into(), kind: None }).unwrap();
    let f = look("thalamus");
    assert_eq!(f.items.iter().map(|x| x.release.name.as_str()).collect::<Vec<_>>(), ["Thalamus Tribute"]);
    assert_eq!(f.made.iter().map(|m| (m.item.release.name.as_str(), m.item.versions, m.why.as_str())).collect::<Vec<_>>(), [("Armalyte", 2, "Published by Thalamus")]);
    assert_eq!(look("john kemp").made[0].why, "Code by Dan Phillips & John Kemp");
    assert_eq!(look("martin walker").made[0].why, "Music by Martin Walker");
    // Their own games come before those they shared.
    let games = [G { id: 1, name: "Shared", musician: "Al & Rob", ..Default::default() }, G { id: 2, name: "Own", musician: "Rob", ..Default::default() }];
    let i = World::new(&games, &[("CSDB/O/OAAA - OZZZ/Own/T/Own/a.d64", "x"), ("CSDB/S/SAAA - SZZZ/Shared/T/Shared/a.d64", "x")]).index();
    assert_eq!(i.look(&Query::Text { text: "rob".into(), kind: None }).unwrap().made.iter().map(|m| m.item.release.name.as_str()).collect::<Vec<_>>(), ["Own", "Shared"]);
}

#[test]
fn games_that_are_not_in_the_library_are_not_listed() {
    let w = World::new(&TWO, &[("GB/K/KAAA - KZZZ/Kung Fu/KUNGFU1.T64", "one")]);
    let i = w.index();
    let made = |t: &str| i.look(&Query::Text { text: t.into(), kind: None }).unwrap().made.len();
    assert_eq!((made("thalamus"), made("game 2000"), made("Load'N'Run")), (0, 0, 1));
}

#[test]
fn a_numbered_screenshot_belongs_to_its_own_game() {
    let games = [G { id: 1, name: "Kung Fu", shot: r"K\Kung_Fu.png", ..Default::default() }, G { id: 2, name: "Kung Fu", shot: r"K\Kung_Fu_2.png", ..Default::default() }];
    let w = World::new(&games, &[("CSDB/K/KAAA - KZZZ/Kung Fu/Triad/Kung Fu/a.d64", "x")]);
    for f in ["Kung_Fu.png", "Kung_Fu_1.png", "Kung_Fu_2.png", "Kung_Fu_2_1.png", "Kung_Fu_Pixel.png"] { touch(&w.at("GB/Screenshots/K"), f) }
    let i = w.index();
    let shots = |id| i.page(&w.at("GB"), id).unwrap().shots.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert_eq!(shots(1), ["Kung_Fu.png", "Kung_Fu_1.png"]);
    assert_eq!(shots(2), ["Kung_Fu_2.png", "Kung_Fu_2_1.png"]);
}

#[test]
fn programs_and_missing_files_are_not_among_the_extras() {
    let extras = &[("Cover", r"Cover\A\a.jpg"), ("Original Tape", r"Tapes\A\a.zip"), ("Video", r"Videos\a.avi"), ("Advert", r"Adverts\A\gone.jpg"), ("Manual", r"Docs\A\a.pdf"), ("Website", "http://example.org/")];
    let w = World::new(&[G { id: 1, name: "A", extras, ..Default::default() }], &[]);
    for f in ["Cover/A/a.jpg", "Tapes/A/a.zip", "Docs/A/a.pdf"] { touch(&w.at("GB/Extras"), f) }
    let i = w.index();
    let names = || i.page(&w.at("GB"), 1).unwrap().extras.into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert_eq!(names(), ["Cover", "Manual", "Website"]);
    // Without the drive there is still the rest of the page.
    fs::rename(w.at("GB"), w.at("away")).unwrap();
    let p = i.page(&w.at("GB"), 1).unwrap();
    assert!(!p.connected && p.game.name == "A");
    assert_eq!(names(), ["Website"]);
}

#[test]
fn a_file_is_not_said_to_be_a_game_when_another_games_zip_cannot_be_read() {
    // Disks are all one size, so a name and size that fit prove nothing.
    let games = [G { id: 1, name: "Navy Moves", zip: r"m\MOVES_00001_01.zip", inside: &[("MOVES.D64", "aaa")], ..Default::default() }, G { id: 2, name: "Navy Moves", zip: r"m\MOVES_00002_01.zip", ..Default::default() }];
    for says in ["bbb", "aaa"] {
        let i = World::new(&games, &[("GB/N/NAAA - NZZZ/Navy Moves/MOVES.D64", says)]).index();
        assert_eq!(ids(i.matched(&release(&i, "GAMEBase-games", "Navy Moves"), false, None)), (false, vec![1, 2]), "{says}");
    }
}

#[test]
fn a_page_lists_only_versions_that_could_be_its_game() {
    let mut games = TWO.to_vec();
    games.push(G { id: 21, name: "Kung Fu", zip: r"k\KUNGFU3_00021_01.zip", ..Default::default() });
    games.extend([G { id: 30, name: "Leo", publisher: "Acme", ..Default::default() }, G { id: 31, name: "Ninja, The", ..Default::default() }, G { id: 32, name: "Ninja, The [Preview]", ..Default::default() }]);
    let w = World::new(&games, &[("GB/K/KAAA - KZZZ/Kung Fu/KUNGFU1.T64", "one"), ("GB/K/KAAA - KZZZ/Kung Fu/KUNGFU2.D64", "two"), ("CSDB/K/KAAA - KZZZ/Kung Fu/Triad/Kung Fu/a.d64", "x"),
        ("CSDB/O/OAAA - OZZZ/Ole/Triad/Ole/a.d64", "x"), ("CSDB/N/NAAA - NZZZ/The Ninja/Triad/The Ninja/a.d64", "x"), ("CSDB/N/NAAA - NZZZ/The Ninja/Remember/The Ninja Preview/a.d64", "x")]);
    let i = w.index();
    let versions = |id| i.versions_of(id).unwrap().iter().map(|r| format!("{} {}", r.entries[0].collection, r.name)).collect::<Vec<_>>();
    // GameBase's folder has other games called Kung Fu, but not this one.
    assert_eq!(versions(21), ["CSDB-games Kung Fu"]);
    assert_eq!((versions(31), versions(32)), (vec!["CSDB-games The Ninja".to_string()], vec!["CSDB-games The Ninja Preview".to_string()]));
    // "Ole" isn't "Leo, the" some other way round.
    assert!(!i.has_game(30) && i.look(&Query::Text { text: "acme".into(), kind: None }).unwrap().made.is_empty());
}

#[test]
fn a_makers_list_has_all_of_their_games_and_nobody_elses() {
    let games = [
        G { id: 1, name: "Elite", publisher: "Firebird", zip: r"e\ELITE-E_00001_01.zip", ..Default::default() }, G { id: 2, name: "Elite", publisher: "Firebird", zip: r"e\ELITE-D_00002_01.zip", ..Default::default() },
        G { id: 3, name: "Other", publisher: "Firebirds United", ..Default::default() }, G { id: 4, name: "Drawn", publisher: "Acme", ..Default::default() },
    ];
    let w = World::new(&games, &[("GB/E/EAAA - EZZZ/Elite/ELITE-E.D64", "e"), ("GB/E/EAAA - EZZZ/Elite/ELITE-D.D64", "d"), ("CSDB/O/OAAA - OZZZ/Other/Triad/Other/a.d64", "x"), ("CSDB/D/DAAA - DZZZ/Drawn/Triad/Drawn/a.d64", "x")]);
    Connection::open(w.at("GB/GBC.sqlitedb")).unwrap().execute_batch("INSERT INTO Artists VALUES(9, 'Ann, Bob Artist & Cat'); UPDATE Games SET AR_Id = 9 WHERE GA_Id = 4").unwrap();
    let i = w.index();
    let made = |name: &str| i.look(&Query::Maker(name.into())).unwrap().made.iter().map(|m| (m.game, m.files.clone())).collect::<Vec<_>>();
    // Both have the same title and folder, but each has its own file.
    assert_eq!(made("Firebird"), [(1, vec!["ELITE-E.D64".to_string()]), (2, vec!["ELITE-D.D64".to_string()])]);
    assert_eq!(made("Bob Artist"), [(4, vec![])]);
}

#[test]
fn gamebase_says_what_year_a_game_is_from_and_tunes_only_if_it_does_not_know() {
    let g = |id, name, year, publisher| G { id, name, year, publisher, ..Default::default() };
    let games = [g(1, "Aces, The", 1984, "Virgin"), g(2, "Blank", 9992, ""), g(3, "Soon", 1984, "(Preview)"), g(4, "Not Here", 1984, "Acme"), g(5, "Last", 2023, "Acme"), g(6, "Twins", 1984, "One"), g(7, "Twins", 1984, "Two"),
        G { zip: r"t\TWINS1_00008_01.zip", ..g(8, "Pair", 1984, "One") }, G { zip: r"t\TWINS2_00009_01.zip", ..g(9, "Pair", 1984, "Two") }];
    let crack = |n: &str, by: &str| format!("CSDB/{0}/{0}AAA - {0}ZZZ/{n}/{by}/{n}/a.d64", &n[..1]);
    let mut files: Vec<String> = ["Aces", "Blank", "Soon", "Unlisted", "Undated", "Last", "Twins", "Pair"].iter().map(|n| crack(n, "Triad")).collect();
    files.extend([crack("Aces", "Ikari"), "GB/P/PAAA - PZZZ/Pair/TWINS1.D64".into(), "GB/P/PAAA - PZZZ/Pair/TWINS2.D64".into()]);
    let w = World::new(&games, &files.iter().map(|f| (f.as_str(), "x")).collect::<Vec<_>>());
    let i = w.index();
    for (n, y) in [("Aces", 2001), ("Blank", 1984), ("Unlisted", 1984), ("Last", 2024), ("Twins", 1984), ("Pair", 1984), ("Soon", 1984)] { i.set_year(n, y, "A tune").unwrap() }
    let of = |year| { let y = i.of_year(year).unwrap(); let mut g: Vec<_> = y.games.into_iter().map(|g| (g.title, g.maker, g.known.map(|k| k.id))).collect(); g.sort(); (g, y.undated.len()) };
    let s = |a: &str, b: &str, id| (a.to_string(), b.to_string(), id);
    // Which of the twins a crack is can't be known, but its tune agrees with one of them. A preview stays out, whatever its tune says.
    assert_eq!(of(1984), (vec![s("aces", "Virgin", Some(1)), s("blank", "A tune", None), s("pair", "One", Some(8)), s("pair", "Two", Some(9)), s("twins", "A tune", None), s("unlisted", "A tune", None)], 0));
    assert_eq!(of(2001).0, []);
    // GameBase has nothing as new as this.
    assert_eq!(of(2024).0, [s("last", "A tune", None)]);
    assert_eq!(i.to_run(1).unwrap().0.len(), 2);
    let (pair, own) = i.to_run(9).unwrap();
    assert_eq!((pair.len(), own), (1, vec!["TWINS2.D64".to_string()]));
    // The list of a year has them too.
    let listed = i.look(&Query::From { year: 1984, kind: Some(Kind::Game), most: 200 }).unwrap();
    assert!(listed.items.iter().any(|x| x.release.name == "Aces" && x.versions == 2));
    // Without GameBase there are only the tunes.
    gamebase::refresh(&i, &w.library(), Some(&w.at("GB")), &|| false, &|| ()).unwrap();
    gamebase::refresh(&i, &w.library(), None, &|| false, &|| ()).unwrap();
    assert_eq!(of(2001).0, [s("aces", "A tune", None)]);
}

#[test]
fn a_year_only_counts_games_that_it_can_list() {
    let g = |id, name| G { id, name, year: 1992, publisher: "Acme", ..Default::default() };
    // The folder with the first one's name has only the third in it.
    let w = World::new(&[g(1, "Danger! Two"), g(2, "Aces"), G { year: 1985, zip: r"d\OTHER_00003_01.zip", ..g(3, "Danger Tow") }], &[("GB/D/DAAA - DZZZ/Danger Two/OTHER.D64", "x"), ("CSDB/A/AAAA - AZZZ/Aces/Triad/Aces/a.d64", "x")]);
    let i = w.index();
    let listed = i.look(&Query::From { year: 1992, kind: Some(Kind::Game), most: 200 }).unwrap();
    assert_eq!(i.of_year(1992).unwrap().games.len(), 2, "one that can't be listed");
    assert_eq!((listed.items.len(), listed.all_items), (1, 1));
}
