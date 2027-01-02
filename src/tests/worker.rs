use super::{entry, touch};
use crate::{csdb::{Csdb, Fetch, Linked}, discs::Disc, library::Library, model::merge, store::Store, worker::*};
use anyhow::{bail, Result};
use std::{fs, io::Write, path::Path, time::{Duration, SystemTime}};

/// Counts what CSDb would have been asked.
#[derive(Clone, Default)]
struct Counted(std::sync::Arc<std::sync::Mutex<usize>>);
impl Fetch for Counted { fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { *self.0.lock().unwrap() += 1; Ok(format!("<CSDbData><Release><ID>1</ID><ReleaseYear>{}</ReleaseYear></Release></CSDbData>", &crate::capture::day(SystemTime::now())[..4]).into()) } }

struct Down;
impl Fetch for Down { fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { bail!("down") } }

struct World { dir: tempfile::TempDir }
impl World {
    fn new() -> World {
        let w = World { dir: tempfile::tempdir().unwrap() };
        for d in ["tmp", "lib/.db"] { fs::create_dir_all(w.dir.path().join(d)).unwrap() }
        w
    }
    fn at(&self, p: &str) -> std::path::PathBuf { self.dir.path().join(p) }
    fn keeper(&self) -> Keeper<Down> {
        let folders = [("CSDB-games", "Games"), ("CSDB-demos-year", "Demos")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        Keeper::new(Store::open(&self.at("t.db")).unwrap(), Some(Library { root: self.at("lib"), folders }), Csdb::new(Down, Duration::ZERO), self.at("tmp"), self.at("pictures"))
    }
    fn list(name: &str, id: u32) -> String { format!(r#"[{{"name":"{name}","group":"G","year":"{}","path":"{name}/G","id":"{id}"}}]"#, &crate::capture::day(SystemTime::now())[..4]) }
    fn zip(&self, file: &str, name: &str, id: u32) {
        let mut z = zip::ZipWriter::new(fs::File::create(self.at("tmp").join(file)).unwrap());
        z.start_file("X/.releaselog.json", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(Self::list(name, id).as_bytes()).unwrap();
        z.finish().unwrap();
        touch(&self.at("lib"), &format!("Demos/{name}/G/a.d64"));
    }
    fn installed(&self, collection: &str, version: &str) { fs::write(self.at("lib/.db").join(format!("{collection}_db.json")), format!(r#"["{version}"]"#)).unwrap() }
}
fn later(minutes: u64) -> SystemTime { SystemTime::now() + Duration::from_secs(minutes * 60) }
fn disc(k: &Keeper<Down>, v: &str) -> Option<Disc> { k.store.get("disc", v) }

#[test]
fn disc_waits_until_assembly64_has_finished() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "First", 1);
    let mut k = w.keeper();
    assert_eq!(k.look(SystemTime::now()), [News::Updating(true)]);
    assert!(disc(&k, "5.1.2").is_none());
    assert_eq!(k.look(later(3)), [News::Updating(false), News::Disc("5.1.2".into())]);
    assert_eq!(disc(&k, "5.1.2").unwrap().picks.len(), 1);
    assert_eq!(k.look(later(4)), []);
}

#[test]
fn a_zip_still_downloading_is_read_once_it_is_whole() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "First", 1);
    let p = w.at("tmp/CSDB-demos-year_5.1.2-5.1.1_delta.zip");
    let whole = fs::read(&p).unwrap();
    fs::write(&p, &whole[..40]).unwrap();
    let mut k = w.keeper();
    k.look(SystemTime::now());
    fs::write(&p, &whole).unwrap();
    k.look(later(3));
    assert_eq!(k.store.releases("5.1.2").len(), 1);
}

#[test]
fn missed_updates_become_one_disc() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.1-5.1.0_delta.zip", "Older", 1);
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "Newer", 2);
    let mut k = w.keeper();
    k.look(later(3));
    assert_eq!(k.store.versions().len(), 1);
    assert_eq!(k.store.releases("5.1.2").len(), 2);
}

#[test]
fn deleted_lists_are_recovered_from_the_library() {
    let w = World::new();
    fs::create_dir_all(w.at("lib/Demos")).unwrap();
    fs::write(w.at("lib/Demos/.releaselog.json"), World::list("Kept", 1)).unwrap();
    w.installed("CSDB-demos-year", "5.1.2");
    let mut k = w.keeper();
    assert!(k.look(later(3)).contains(&News::Disc("5.1.2".into())));
    assert_eq!(k.store.releases("5.1.2")[0].name, "Kept");
}

#[test]
fn new_games_are_noticed_when_their_list_is_gone() {
    let w = World::new();
    let game = |t: &str| touch(&w.at("lib"), &format!("Games/B/BAAA - BZZZ/{t}/Shadow/a.d64"));
    game("Bomb Jack");
    w.installed("CSDB-games", "5.1.1");
    w.keeper().look(later(3)); // remembers what is there now
    game("Bomber");
    w.installed("CSDB-games", "5.1.2");
    let mut k = w.keeper();
    k.look(later(3));
    let r = k.store.releases("5.1.2");
    assert_eq!(r.iter().map(|r| (r.name.as_str(), r.group.as_str())).collect::<Vec<_>>(), [("Bomber", "Shadow")]);
    assert_eq!(disc(&k, "5.1.2").unwrap().picks[0].reason, "New to your library, date unknown");
}

#[test]
fn drive_not_connected_makes_no_disc_and_does_no_harm() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "First", 1);
    let mut k = w.keeper();
    k.library.as_mut().unwrap().root = Path::new("/no/such/drive").into();
    assert!(!k.look(later(3)).contains(&News::Disc("5.1.2".into())));
    k.library.as_mut().unwrap().root = w.at("lib");
    assert!(k.look(later(4)).contains(&News::Disc("5.1.2".into())));
}

#[test]
fn releases_nobody_has_looked_at_are_not_looked_up() {
    let w = World::new();
    let year = &crate::capture::day(SystemTime::now())[..4];
    let many: Vec<String> = (1..=40).map(|i| format!(r#"{{"name":"T{i}","group":"G","year":"{year}","path":"T{i}/G","id":"{i}"}}"#)).collect();
    fs::create_dir_all(w.at("lib/Demos")).unwrap();
    fs::write(w.at("lib/Demos/.releaselog.json"), format!("[{}]", many.join(","))).unwrap();
    for i in 1..=40 { touch(&w.at("lib"), &format!("Demos/T{i}/G/a.d64")) }
    w.installed("CSDB-demos-year", "5.1.2");
    let (asked, k) = (Counted::default(), w.keeper());
    crate::csdb::set_contact(&k.store, "me@example.org").unwrap();
    let k = Keeper::new(k.store, k.library, Csdb::new(asked.clone(), Duration::ZERO), k.updates, k.pictures);
    let (ask, asks) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || k.run(asks, |_| ()));
    std::thread::sleep(Duration::from_millis(400));
    drop(ask);
    t.join().unwrap();
    // Making the disc checks only the few releases it draws.
    assert!((1..=3).contains(&*asked.0.lock().unwrap()), "{}", asked.0.lock().unwrap());
}

#[test]
fn asking_for_another_disc_without_the_drive_keeps_the_one_there_is() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "First", 1);
    let mut k = w.keeper();
    k.look(later(3));
    let before = disc(&k, "5.1.2").unwrap();
    k.library.as_mut().unwrap().root = Path::new("/no/such/drive").into();
    assert!(k.make("5.1.2").is_err());
    assert_eq!(disc(&k, "5.1.2").unwrap(), before);
}

#[test]
fn a_competition_that_arrives_after_the_disc_still_gets_its_own() {
    let w = World::new();
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "First", 1);
    let mut k = w.keeper();
    k.look(later(3));
    let before = disc(&k, "5.1.2");
    let mut z = zip::ZipWriter::new(fs::File::create(w.at("tmp/CSDB-music-year-party-group_5.1.2-5.1.1_delta.zip")).unwrap());
    z.start_file("X/.releaselog.json", zip::write::SimpleFileOptions::default()).unwrap();
    let rows: Vec<String> = (1..=6).map(|i| format!(r#"{{"name":"T{i}","group":"G{i}","year":"2026","path":"2026/Big Party 2026/C64 Music/0{i}. G{i}","id":"{}"}}"#, 100 + i)).collect();
    z.write_all(format!("[{}]", rows.join(",")).as_bytes()).unwrap();
    z.finish().unwrap();
    assert!(k.look(later(4)).contains(&News::Shelf));
    assert_eq!(k.store.get::<Vec<(i32, String)>>("competitions", "5.1.2").unwrap(), [(2026, "Big Party 2026".to_string())]);
    assert_eq!(disc(&k, "5.1.2"), before);
}

#[test]
fn an_empty_release_is_marked_without_waiting_for_csdb() {
    let w = World::new();
    let release = |n: u32| merge(vec![entry("CSDB-demos-year", &format!("T{n}/G"), n, &format!("T{n}"), "G", 2026)]).remove(0);
    touch(&w.at("lib"), "Demos/T1/G/a.d64");
    fs::create_dir_all(w.at("lib/Demos/T2")).unwrap();
    let (asked, k) = (Counted::default(), w.keeper());
    crate::csdb::set_contact(&k.store, "me@example.org").unwrap();
    let k = Keeper::new(k.store, k.library, Csdb::new(asked.clone(), Duration::ZERO), k.updates, k.pictures);
    let (ask, asks) = std::sync::mpsc::channel();
    let (tell, news) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || k.run(asks, move |n| { let _ = tell.send((n, *asked.0.lock().unwrap())); }));
    ask.send(Ask::Show(vec![release(1), release(2)])).unwrap();
    let first = std::iter::from_fn(|| news.recv_timeout(Duration::from_secs(5)).ok()).find(|(n, _)| *n == News::Looked("2".into()));
    drop(ask);
    t.join().unwrap();
    assert_eq!(first.unwrap().1, 0, "CSDb requests made before it was marked");
    assert_eq!(Store::open(&w.at("t.db")).unwrap().get::<bool>("empty", "2"), Some(true));
}

fn missing(news: Vec<News>) -> Option<Vec<String>> { news.into_iter().find_map(|n| match n { News::Missing(m) => Some(m), _ => None }) }

#[test]
fn a_collection_whose_folder_has_gone_is_reported_until_it_is_back() {
    let w = World::new();
    fs::create_dir_all(w.at("lib/Games")).unwrap();
    w.installed("CSDB-games", "5.1.2");
    let mut k = w.keeper();
    // Never installed, so not missing.
    assert_eq!(missing(k.look(later(3))), None);
    // Assembly64 removes the old folder before it downloads the new one.
    w.installed("CSDB-demos-year", "5.1.1");
    w.zip("CSDB-games_5.1.2-5.1.1_delta.zip", "First", 1);
    fs::remove_dir_all(w.at("lib/Demos")).unwrap();
    assert_eq!(missing(k.look(SystemTime::now())), None);
    assert_eq!(missing(k.look(later(3))), Some(vec!["CSDB-demos-year".to_string()]));
    assert_eq!(missing(k.look(later(4))), None);
    // With the drive unplugged there is nothing to say about folders.
    let root = std::mem::replace(&mut k.library.as_mut().unwrap().root, "/no/such/drive".into());
    assert_eq!(missing(k.look(later(5))), None);
    k.library.as_mut().unwrap().root = root;
    fs::create_dir_all(w.at("lib/Demos")).unwrap();
    assert_eq!(missing(k.look(later(6))), Some(vec![]));
}

#[test]
fn a_hidden_warning_returns_only_if_the_folder_goes_again() {
    let w = World::new();
    w.installed("CSDB-demos-year", "5.1.1");
    let gone = Some(vec!["CSDB-demos-year".to_string()]);
    assert_eq!(missing(w.keeper().look(later(3))), gone);
    hide_missing(&w.keeper().store, gone.as_ref().unwrap()).unwrap();
    assert_eq!(missing(w.keeper().look(later(4))), None);
    fs::create_dir_all(w.at("lib/Demos")).unwrap();
    w.keeper().look(later(5));
    fs::remove_dir_all(w.at("lib/Demos")).unwrap();
    assert_eq!(missing(w.keeper().look(later(6))), gone);
}

/// Runs the keeper on these questions, and gives each competition's news with how often CSDb had been asked by then.
fn competitions_of(k: Keeper<Counted>, asked: Counted, asks: &[(i32, &str)]) -> Vec<(String, usize)> {
    let (ask, asks_in) = std::sync::mpsc::channel();
    let (tell, news) = std::sync::mpsc::channel();
    for (year, name) in asks { ask.send(Ask::Party { year: *year, name: name.to_string(), version: None }).unwrap() }
    let t = std::thread::spawn(move || k.run(asks_in, move |n| { let _ = tell.send((n, *asked.0.lock().unwrap())); }));
    let mut all = vec![];
    // Every competition gets an answer, however slow the machine is. CSDb is asked after that, which may not bring any news.
    while let Ok((n, c)) = news.recv_timeout(Duration::from_secs(if all.len() < asks.len() { 20 } else { 2 })) { if let News::Party { name, .. } = n { all.push((name, c)) } }
    drop(ask);
    t.join().unwrap();
    all
}

#[test]
fn csdb_is_only_asked_about_the_last_competition_opened() {
    let w = World::new();
    let (asked, k) = (Counted::default(), w.keeper());
    crate::csdb::set_contact(&k.store, "me@example.org").unwrap();
    let c = "CSDB-music-year-party-group";
    let all = ["Zoo 2026", "Arok 2026"].iter().enumerate().map(|(i, p)| entry(c, &format!("2026/{p}/C64 Music/01. G"), 100 + i as u32, "T", "G", 2026)).collect();
    k.store.add(&crate::capture::Captured { version: "5.1.1".into(), collection: c.into(), seen: "2026-01-01".into(), entries: all }).unwrap();
    let k = Keeper::new(k.store, k.library, Csdb::new(asked.clone(), Duration::ZERO), k.updates, k.pictures);
    // Both are answered first. Only then is CSDb asked, about one release of the second.
    assert_eq!(competitions_of(k, asked.clone(), &[(2026, "Zoo 2026"), (2026, "Arok 2026")]), [("Zoo 2026".to_string(), 0), ("Arok 2026".to_string(), 0)]);
    assert_eq!(*asked.0.lock().unwrap(), 1);
}

#[test]
fn a_number_kept_by_name_alone_is_only_used_for_the_right_year() {
    let w = World::new();
    let k = w.keeper();
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let e = crate::csdb::Event { id: 77, name: "Meeting".into(), date: Some("1996-11-02".into()), entries: vec![] };
    k.store.put("event", "77", &serde_json::json!({ "asked": now, "value": e })).unwrap();
    k.store.put("party", "Meeting", &77).unwrap();
    let k = Keeper::new(k.store, k.library, Csdb::new(Counted::default(), Duration::ZERO), k.updates, k.pictures);
    // The last one asked about is the one looked up, so each has its own turn.
    competitions_of(k, Counted::default(), &[(1997, "Meeting")]);
    let k = w.keeper();
    assert_eq!(k.store.get::<u32>("party", "1997|meeting"), None);
    let k = Keeper::new(k.store, k.library, Csdb::new(Counted::default(), Duration::ZERO), k.updates, k.pictures);
    competitions_of(k, Counted::default(), &[(1996, "Meeting")]);
    assert_eq!(w.keeper().store.get::<u32>("party", "1996|meeting"), Some(77));
}

/// CSDb with one party and one release from it.
struct OneParty;
impl Fetch for OneParty { fn get(&self, url: &str, _: &str) -> Result<Vec<u8>> {
    if url.contains("type=release&id=9") { return Ok(b"<CSDbData><Release><ID>9</ID></Release></CSDbData>".to_vec()) }
    if url.contains("type=release") { return Ok(b"<CSDbData><Release><ID>5</ID><ReleasedAt><Event><ID>77</ID></Event></ReleasedAt></Release></CSDbData>".to_vec()) }
    Ok("<CSDbData><Event><ID>77</ID><Name>Fjälldata 2024</Name><StartYear>2024</StartYear></Event></CSDbData>".into())
}
    fn assembly(&self, _: &str) -> Result<Vec<u8>> { Ok(br#"[{"id":"5","name":"Dream","group":"G","year":2024,"category":4}]"#.to_vec()) }
}

#[test]
fn an_entry_leads_to_its_competition_unless_that_has_another_name_or_year() {
    for (year, name, number) in [(2024, "Fjälldata 2024", Some(77)), (2024, "Zoo 2024", None), (2023, "Fjälldata 2024", None)] {
        let w = World::new();
        let k = w.keeper();
        crate::csdb::set_contact(&k.store, "me@example.org").unwrap();
        let k = Keeper::new(k.store, k.library, Csdb::new(OneParty, Duration::ZERO), k.updates, k.pictures);
        let (ask, asks) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || k.run(asks, |_| {}));
        let kept = w.keeper().store;
        let until_asked = |id: &str| { let t = std::time::Instant::now(); while kept.get::<serde_json::Value>("release", id).is_none() { assert!(t.elapsed() < Duration::from_secs(20), "{id}"); std::thread::sleep(Duration::from_millis(5)) } };
        // The title came from elsewhere in the library, and the folder is the competition's.
        let mut e = entry("CSDB-music-year-party-group", &format!("{year}/{name}/C64 Music/01. G"), 1, "Dream", "G", 0);
        e.id = None;
        let r = merge(vec![e]).remove(0);
        ask.send(Ask::Party { year, name: name.into(), version: None }).unwrap();
        ask.send(Ask::Show(vec![r])).unwrap();
        until_asked("5");
        // Anything asked now waits its turn behind the competition.
        ask.send(Ask::Show(vec![merge(vec![entry("CSDB-music", "Last", 9, "Last", "G", 0)]).remove(0)])).unwrap();
        until_asked("9");
        drop(ask);
        t.join().unwrap();
        assert_eq!(kept.get::<u32>("party", &crate::party::competition(year, name)), number, "{name} {year}");
    }
}

#[test]
fn a_pasted_link_is_kept_only_if_it_is_for_that_competition() {
    let w = World::new();
    crate::csdb::set_contact(&w.keeper().store, "me@example.org").unwrap();
    let link = |year, name: &str, link| {
        let k = w.keeper();
        let k = Keeper::new(k.store, k.library, Csdb::new(OneParty, Duration::ZERO), k.updates, k.pictures);
        let (ask, asks) = std::sync::mpsc::channel();
        let (tell, news) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || k.run(asks, move |n| { let _ = tell.send(n); }));
        ask.send(Ask::Link { year, name: name.into(), version: None, link }).unwrap();
        let said = std::iter::from_fn(|| news.recv_timeout(Duration::from_secs(5)).ok()).find_map(|n| match n { News::Linked { result, .. } => Some(result), _ => None });
        drop(ask);
        t.join().unwrap();
        said.unwrap()
    };
    let kept = |key: &str| w.keeper().store.get::<u32>("party", key);
    // Another party, and the same one in another year.
    for (year, name) in [(2024, "Zoo 2024"), (2023, "Fjälldata 2024")] {
        let e = link(year, name, Linked::Event(77)).unwrap_err();
        assert!(e.contains("Fjälldata 2024"), "{e}");
        assert_eq!(kept(&crate::party::competition(year, name)), None);
    }
    assert!(link(2024, "Fjälldata 2024", Linked::Release(9)).is_err());
    // The folder's name may be garbled or punctuated differently, and an entry's page will do.
    assert_eq!(link(2024, "FjÃ¤lldata - 2024", Linked::Release(5)), Ok(()));
    assert_eq!(kept("2024|fjälldata - 2024"), Some(77));
}

/// A library with this many demos from 1988, which has been read.
fn from_1988(w: &World, demos: usize) -> std::path::PathBuf {
    let index = crate::index::Index::open(&w.at("library.db")).unwrap();
    let copies: Vec<_> = (0..demos).map(|n| {
        touch(&w.at("lib/Demos"), &format!("1988/G/Demo {n}/a.d64"));
        crate::folders::Copy { path: format!("1988/G/Demo {n}"), title: Some(format!("Demo {n}")), group: Some("G".into()), year: 1988, label: String::new(), files: vec![] }
    }).collect();
    index.replace("CSDB-demos-year", "1", &copies).unwrap();
    index.combine(&[]).unwrap();
    w.at("library.db")
}

#[test]
fn an_old_disk_is_saved_and_another_is_different() {
    let w = World::new();
    let (index, mut k) = (from_1988(&w, 6), w.keeper());
    let mut names = || { k.make_old(1988, &index).unwrap(); let d: crate::shelf::OldDisk = k.store.get("old disk", "1988").unwrap(); d.releases.into_iter().map(|r| r.name).collect::<Vec<_>>() };
    let (one, two) = (names(), names());
    assert_eq!((one.len(), two.len()), (3, 3));
    assert!(one.iter().all(|n| !two.contains(n)), "{one:?} {two:?}");
}

#[test]
fn without_the_drive_the_old_disk_there_is_stays() {
    let w = World::new();
    let (index, mut k) = (from_1988(&w, 6), w.keeper());
    k.make_old(1988, &index).unwrap();
    let had: crate::shelf::OldDisk = k.store.get("old disk", "1988").unwrap();
    fs::rename(w.at("lib"), w.at("away")).unwrap();
    assert!(k.make_old(1988, &index).unwrap_err().to_string().contains("drive"));
    assert_eq!(k.store.get::<crate::shelf::OldDisk>("old disk", "1988"), Some(had));
    // Nor is one with nothing on it saved.
    fs::rename(w.at("away"), w.at("lib")).unwrap();
    assert!(k.make_old(1950, &index).is_err());
    assert!(!k.store.has("old disk", "1950"));
}

/// Assembly64's server with one demo, number 7, that has two disks.
#[derive(Clone, Default)]
struct Served(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
impl Fetch for Served {
    fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { bail!("CSDb is down") }
    fn assembly(&self, url: &str) -> Result<Vec<u8>> {
        self.0.lock().unwrap().push(url.into());
        if url.contains("/aql/0/") { return Ok(br#"[{"id":"7","category":1,"name":"New","group":"G","released":"1989-07-01","updated":"2027-01-01 17:14:21"}]"#.to_vec()) }
        if url.contains("/entries/") { return Ok(br#"{"contentEntry":[{"id":0,"path":"a1.d64","size":4},{"id":1,"path":"a2.d64","size":4}]}"#.to_vec()) }
        Ok(b"data".to_vec())
    }
}
/// Runs a worker with that server until `until` has had enough news, and gives all of it.
fn served(w: &World, asks: Vec<Ask>, until: impl Fn(&News) -> bool + Send + 'static) -> (Vec<News>, Served) {
    let (server, k) = (Served::default(), w.keeper());
    let k = Keeper::new(k.store, k.library, Csdb::new(server.clone(), Duration::ZERO), k.updates, k.pictures);
    let (ask, heard) = std::sync::mpsc::channel();
    let (tell, news) = std::sync::mpsc::channel();
    for a in asks { ask.send(a).unwrap() }
    let t = std::thread::spawn(move || k.run(heard, move |n| { let _ = tell.send(n); }));
    let mut all = vec![];
    while let Ok(n) = news.recv_timeout(Duration::from_secs(3)) { all.push(n); if until(&all[all.len() - 1]) { break } }
    drop(ask);
    t.join().unwrap();
    (all, server)
}
fn fresh_release() -> crate::model::Release { crate::fresh::Item { id: 7, category: 1, name: "New".into(), group: "G".into(), date: None, added: String::new(), ai: false }.release() }

#[test]
fn what_was_just_released_is_listed_and_kept() {
    let w = World::new();
    let (news, _) = served(&w, vec![Ask::Fresh { more: false }], |n| matches!(n, News::Fresh(_)));
    assert!(news.contains(&News::Fresh(Ok(()))), "{news:?}");
    let l = crate::fresh::List::load(&w.keeper().store);
    assert_eq!((l.items.len(), l.items[0].name.as_str(), l.more), (1, "New", false));
    assert!(l.asked > 0);
}

#[test]
fn a_fetched_release_is_ready_and_says_its_format() {
    let w = World::new();
    let (news, _) = served(&w, vec![Ask::Fetch(fresh_release())], |n| matches!(n, News::Fetched { .. }));
    assert!(news.contains(&News::Fetching { key: "7".into(), at: 2, of: 2 }), "{news:?}");
    assert!(news.contains(&News::Fetched { key: "7".into(), result: Ok(()) }), "{news:?}");
    assert!(w.at("Downloads/1/7/a2.d64").is_file());
    assert_eq!(w.keeper().store.get::<String>("format", "7"), Some("D64".into()));
}

#[test]
fn a_fetch_that_was_cancelled_leaves_nothing() {
    let w = World::new();
    let (news, server) = served(&w, vec![Ask::Fetch(fresh_release()), Ask::Forget, Ask::Fresh { more: false }], |n| matches!(n, News::Fresh(_)));
    assert!(!news.iter().any(|n| matches!(n, News::Fetched { .. })), "{news:?}");
    assert!(!w.at("Downloads/1/7").exists());
    assert!(!server.0.lock().unwrap().iter().any(|u| u.contains("/bin/")));
}

#[test]
fn fetched_files_go_once_an_update_has_brought_the_release() {
    let w = World::new();
    touch(&w.at("Downloads"), "1/7/a1.d64");
    touch(&w.at("Downloads"), "1/8/b.d64");
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "New", 7);
    let mut k = w.keeper();
    k.look(SystemTime::now());
    assert!(w.at("Downloads/1/7").exists());
    k.look(later(3));
    assert!(!w.at("Downloads/1/7").exists() && w.at("Downloads/1/8/b.d64").exists());
}

/// An update's list comes before its files.
#[test]
fn a_fetched_release_can_still_be_run_while_its_update_is_arriving() {
    let w = World::new();
    touch(&w.at("Downloads"), "1/7/a1.d64");
    w.zip("CSDB-demos-year_5.1.2-5.1.1_delta.zip", "New", 7);
    fs::remove_dir_all(w.at("lib/Demos/New")).unwrap();
    w.keeper().look(SystemTime::now());
    served(&w, vec![Ask::Show(vec![fresh_release()]), Ask::Fresh { more: false }], |n| matches!(n, News::Fresh(_)));
    assert_eq!(w.keeper().store.get::<bool>(crate::fresh::empty(&fresh_release()), "7"), Some(false));
}

/// Without its list, all there is to go by is the folder's name.
#[test]
fn a_game_found_without_its_list_keeps_the_number_it_was_run_by() {
    let w = World::new();
    touch(&w.at("lib"), "Games/O/OLD - OLD/Old/G/a.d64");
    w.installed("CSDB-games", "5.1.2");
    let mut k = w.keeper();
    k.look(later(1));
    let game = |id| crate::fresh::Item { id, category: 0, name: "New Game".into(), group: "G".into(), date: None, added: String::new(), ai: false };
    crate::fresh::List { items: vec![game(7)], ..Default::default() }.save(&k.store).unwrap();
    touch(&w.at("lib"), "Games/N/NEW - NEW/New Game/G/a.d64");
    touch(&w.at("Downloads"), "0/7/a.d64");
    w.installed("CSDB-games", "5.1.3");
    drop(k);
    let mut k = w.keeper();
    k.look(later(1));
    assert_eq!(k.store.releases("5.1.3").iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["7"]);
    assert!(!w.at("Downloads/0/7").exists());
}
