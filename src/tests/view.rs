//! Drives the real window code without a screen.
use super::ultimate::Pretend;
use crate::{csdb::{set_contact, Fetch}, discs::Disc, place::Place, shelf::Kept, store::Store, view::{self, Do, Page, View}};
use anyhow::Result;
use slint::{platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel}, EventLoopProxy, Platform, WindowAdapter}, ComponentHandle, EventLoopError, Model, PhysicalSize, PlatformError};
use std::{collections::VecDeque, fs, io::Write, path::PathBuf, rc::Rc, sync::{mpsc, Arc, LazyLock, Mutex}, time::{Duration, Instant, SystemTime}};

type Job = Box<dyn FnOnce() + Send>;
type Scene = Box<dyn FnOnce(&Stage) + Send>;
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

struct Loop;
impl EventLoopProxy for Loop {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> { Ok(()) }
    fn invoke_from_event_loop(&self, j: Job) -> Result<(), EventLoopError> { JOBS.lock().unwrap().push_back(j); Ok(()) }
}
struct NoScreen(Rc<MinimalSoftwareWindow>, Instant);
impl Platform for NoScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> { Ok(self.0.clone()) }
    fn duration_since_start(&self) -> Duration { self.1.elapsed() }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> { Some(Box::new(Loop)) }
}
pub struct Stage(Rc<MinimalSoftwareWindow>);
impl Stage {
    /// Runs the window until something is true.
    pub fn until(&self, what: &str, ok: impl Fn() -> bool) {
        let started = Instant::now();
        while !ok() { assert!(started.elapsed() < Duration::from_secs(12), "never happened: {what}"); self.run(20) }
    }
    pub fn run(&self, ms: u64) { self.go(ms, true) }
    /// Runs it while whatever its threads have to say is late.
    fn run_unanswered(&self, ms: u64) { self.go(ms, false) }
    /// What the window looks like now.
    pub fn picture(&self) -> Vec<u16> {
        let mut b = vec![Rgb565Pixel(0); 1200 * 860];
        self.0.request_redraw();
        self.0.draw_if_needed(|r| { r.render(&mut b, 1200); });
        b.into_iter().map(|p| p.0).collect()
    }
    fn go(&self, ms: u64, answered: bool) {
        let (t, mut b) = (Instant::now(), vec![Rgb565Pixel(0); 1200 * 860]);
        while t.elapsed() < Duration::from_millis(ms) {
            while let Some(j) = { let j = if answered { JOBS.lock().unwrap().pop_front() } else { None }; j } { j() }
            slint::platform::update_timers_and_animations();
            self.0.draw_if_needed(|r| { r.render(&mut b, 1200); });
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}
/// Slint allows one window thread per program, so tests take turns on it.
pub fn on_stage(scene: impl FnOnce(&Stage) + Send + 'static) {
    type Turn = (Scene, mpsc::Sender<bool>);
    static STAGE: LazyLock<Mutex<mpsc::Sender<Turn>>> = LazyLock::new(|| {
        let (send, get) = mpsc::channel::<Turn>();
        std::thread::spawn(move || {
            let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            slint::platform::set_platform(Box::new(NoScreen(w.clone(), Instant::now()))).unwrap();
            w.set_size(PhysicalSize::new(1200, 860));
            for (scene, done) in get {
                let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scene(&Stage(w.clone())))).is_ok();
                JOBS.lock().unwrap().clear();
                let _ = done.send(ok);
            }
        });
        Mutex::new(send)
    });
    let (done, result) = mpsc::channel();
    STAGE.lock().unwrap().send((Box::new(scene), done)).unwrap();
    assert!(result.recv().unwrap(), "see the message above");
}

/// Answers like CSDb, and remembers what it was asked.
#[derive(Clone, Default)]
pub struct Csdb { asked: Arc<Mutex<Vec<String>>>, slow: u64, no_picture: bool, assembly: &'static str, /** How many things were just released on Assembly64's server, which may fail or keep sending the same ones. Music is only among the oldest ten. */ fresh: u32, stuck: bool, trouble: Arc<std::sync::atomic::AtomicBool> }
impl Fetch for Csdb {
    fn assembly(&self, url: &str) -> Result<Vec<u8>> {
        if self.fresh == 0 { return Ok(self.assembly.into()) }
        self.asked.lock().unwrap().push(url.into());
        std::thread::sleep(Duration::from_millis(self.slow));
        if self.trouble.load(std::sync::atomic::Ordering::SeqCst) { anyhow::bail!("it is down") }
        if let Some(from) = url.split("/aql/").nth(1) {
            // Those, and then what the update brought.
            let from: u32 = if self.stuck { 0 } else { from.split('/').next().unwrap().parse()? };
            let new = self.fresh;
            let all: Vec<_> = (0..new + 30).skip(from as usize).take(50).map(|i| {
                let (id, added) = if i < new { (600 - i, if i < 20 { "2027-01-01 17:14:21" } else { "2026-12-30 07:57:55" }) } else { (39 - (i - new), "2026-12-25 12:27:00") };
                serde_json::json!({ "id": id.to_string(), "category": if i % 2 == 0 && (new - 10..new).contains(&i) { 4 } else { i % 2 }, "name": format!("New {id}"), "group": "Ozone", "released": if i == 0 { "1989-07-01" } else { "2026-12-30" }, "updated": added, "aiContent": i == 1 })
            }).collect();
            return Ok(serde_json::to_vec(&all)?)
        }
        if url.contains("/charts/graphics") { anyhow::bail!("it is down") }
        // The library has the second.
        if url.contains("/charts/") { return Ok(br#"[{"category":1,"id":"700","name":"Best","siteRating":9.86},{"category":1,"id":"901","name":"Legacy","siteRating":9.5}]"#.to_vec()) }
        if url.contains("/entries/") { return Ok(br#"{"contentEntry":[{"id":0,"path":"x side1.d64","size":4},{"id":1,"path":"x side2.d64","size":4}]}"#.to_vec()) }
        Ok(b"data".to_vec())
    }
    fn get(&self, url: &str, _: &str) -> Result<Vec<u8>> {
        self.asked.lock().unwrap().push(url.into());
        std::thread::sleep(Duration::from_millis(self.slow));
        if url.contains("/gfx/") { let mut b = std::io::Cursor::new(vec![]); image::DynamicImage::new_rgb8(8, 8).write_to(&mut b, image::ImageFormat::Png)?; return Ok(b.into_inner()) }
        let id = url.split("id=").nth(1).unwrap().split('&').next().unwrap();
        if url.contains("type=event") {
            let entry = |id, name, place| format!("<Release><ID>{id}</ID><Name>{name}</Name><Achievement><Place>{place}</Place></Achievement><ScreenShot>https://csdb.dk/gfx/releases/5000/{id}.png</ScreenShot></Release>");
            return Ok(format!("<CSDbData><Event><ID>{id}</ID><Name>Zoo 2026</Name><StartYear>2026</StartYear><Compo><Type>C64 Music</Type><Releases>{}{}</Releases></Compo></Event></CSDbData>", entry(5003, "Dream", 3), entry(5005, "Real", 5)).into())
        }
        if self.no_picture { return Ok(format!("<CSDbData><Release><ID>{id}</ID><ReleaseYear>{}</ReleaseYear></Release></CSDbData>", year()).into()) }
        Ok(format!("<CSDbData><Release><ID>{id}</ID><ReleaseYear>{}</ReleaseYear><ScreenShot>https://csdb.dk/gfx/releases/0/{id}.png</ScreenShot></Release></CSDbData>", year()).into())
    }
}
fn year() -> String { crate::capture::day(SystemTime::now())[..4].into() }

/// Assembly64 with thirty games, each with three disk images.
pub struct World(tempfile::TempDir);
impl World {
    pub fn new() -> World {
        let w = World(tempfile::tempdir().unwrap());
        for d in ["home/.assembly64/persistent", "home/.assembly64/tmp", "lib", "vice"] { fs::create_dir_all(w.at(d)).unwrap() }
        fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"}]"#).unwrap();
        let ids: Vec<u32> = (10..40).collect();
        for i in &ids { for f in ["x side1.d64", "x side2.d64", "extra.d64"] { super::touch(&w.at("lib/Games"), &format!("Game{i}/Grp/{f}")) } }
        let zip = w.at("home/.assembly64/tmp/CSDB-games_5.1.2-5.1.1_delta.zip");
        let mut z = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        z.start_file("X/.releaselog.json", zip::write::SimpleFileOptions::default()).unwrap();
        let rows: Vec<String> = ids.iter().map(|i| format!(r#"{{"name":"Game {}","group":"Grp","year":"{}","path":"Game{i}/Grp","id":"{i}"}}"#, "abcdefghijklmnopqrstuvwxyz1234"[*i as usize - 10..][..1].repeat(3), year())).collect();
        z.write_all(format!("[{}]", rows.join(",")).as_bytes()).unwrap();
        z.finish().unwrap();
        fs::File::options().write(true).open(&zip).unwrap().set_modified(SystemTime::now() - Duration::from_secs(600)).unwrap();
        #[cfg(unix)]
        for x in ["x64sc", "vsid"] {
            use std::os::unix::fs::PermissionsExt;
            fs::write(w.at("vice").join(x), "#!/bin/sh\nexec sleep 30\n").unwrap();
            fs::set_permissions(w.at("vice").join(x), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let s = w.store();
        s.put("settings", "library", &w.at("lib")).unwrap();
        s.put("settings", "vice", &w.at("vice")).unwrap();
        w
    }
    pub fn at(&self, p: &str) -> PathBuf { self.0.path().join(p) }
    pub fn place(&self) -> Place { crate::place::find(&self.at("home")).unwrap() }
    pub fn store(&self) -> Store { Store::open(&self.place().db()).unwrap() }
    pub fn open(&self, c: Csdb) -> Rc<View> {
        let v = view::open(&self.at("home"), self.place(), c, Duration::ZERO).unwrap();
        v.window.show().unwrap();
        v
    }
    fn stored(&self) -> Vec<String> { self.store().get::<Disc>("disc", "5.1.2").map(|d| d.picks.into_iter().map(|p| p.key).collect()).unwrap_or_default() }
}
pub fn shown(v: &View) -> Vec<String> { v.window.get_picks().iter().map(|t| t.key.to_string()).collect() }

#[test]
fn starring_after_going_back_keeps_the_disc_on_screen() {
    on_stage(|s| {
        let w = World::new();
        set_contact(&w.store(), "me@example.org").unwrap();
        let v = w.open(Csdb { slow: 60, ..Default::default() });
        s.until("first disk", || !shown(&v).is_empty());
        let old = shown(&v);
        v.window.invoke_another();
        v.window.invoke_open_box_page();
        s.until("another disk", || w.stored() != old && !v.window.get_busy());
        assert_eq!(v.window.get_page(), Page::Box);
        v.window.invoke_back();
        s.run(50);
        v.window.invoke_star_disc();
        let kept: Vec<String> = w.store().all::<Kept>("starred disc").remove(0).1.disc.picks.into_iter().map(|p| p.key).collect();
        assert_eq!(shown(&v), kept);
    })
}

#[test]
fn files_that_turn_up_later_can_be_run() {
    on_stage(|s| {
        let w = World::new();
        set_contact(&w.store(), "me@example.org").unwrap();
        let game = w.at("lib/Games/Game10/Grp");
        fs::rename(&game, w.at("held")).unwrap();
        let empty = |v: &View| v.window.get_box_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.key == "10").map(|t| (t.empty, t.has_image));
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.invoke_open_box_page();
        s.until("marked as empty, with its picture", || empty(&v) == Some((true, true)));
        drop(v);
        fs::rename(w.at("held"), &game).unwrap();
        let v = w.open(Csdb::default());
        s.until("disc", || !shown(&v).is_empty());
        v.window.invoke_open_box_page();
        s.until("no longer empty", || empty(&v) == Some((false, true)));
    })
}

#[test]
fn disk_order_is_saved_even_if_vice_has_closed() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        let key = shown(&v)[0].clone();
        v.window.global::<Do>().invoke_run(key.as_str().into());
        assert_eq!(v.window.get_disks().row_count(), 2);
        v.window.invoke_fix_disks();
        // Leave out the first and it is now side 2 that starts.
        let first = v.window.get_disk_files().iter().position(|f| f.disk == 1).unwrap();
        v.window.invoke_toggle_disk(first as i32);
        v.window.invoke_close_vice();
        v.window.invoke_save_disks(false);
        assert_eq!(w.store().get::<Vec<PathBuf>>("disks", &key), Some(vec!["x side2.d64".into()]));
    })
}

#[test]
fn only_what_is_on_screen_is_looked_up() {
    on_stage(|s| {
        let w = World::new();
        let csdb = Csdb::default();
        let v = w.open(csdb.clone());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.invoke_open_box_page();
        s.run(300);
        v.window.invoke_back();
        v.window.invoke_open_settings();
        v.window.invoke_save_email("me@example.org".into());
        s.run(500);
        assert!(csdb.asked.lock().unwrap().is_empty(), "{:?}", csdb.asked.lock().unwrap());
        v.window.invoke_back();
        s.until("pictures for the disk", || v.window.get_picks().iter().all(|t| t.has_image));
        let asked: std::collections::HashSet<String> = csdb.asked.lock().unwrap().iter().filter(|u| u.contains("type=")).cloned().collect();
        assert_eq!(asked.len(), shown(&v).len());
    })
}

#[test]
fn the_first_disc_does_not_interrupt_settings() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        v.window.invoke_open_settings();
        s.until("the disk is made", || !w.stored().is_empty() && !shown(&v).is_empty());
        assert_eq!(v.window.get_page(), Page::Settings);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Mixed);
    })
}

#[test]
fn making_another_disc_without_the_drive_says_so_and_keeps_the_disc() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        let before = shown(&v);
        fs::rename(w.at("lib"), w.at("unplugged")).unwrap();
        v.window.invoke_another();
        s.run(300);
        assert!(v.window.get_status().contains("Connect the drive") && !v.window.get_busy());
        assert_eq!((shown(&v), w.stored()), (before.clone(), before));
    })
}

#[cfg(unix)]
#[test]
fn a_save_is_kept_when_vice_closes_and_used_next_time() {
    on_stage(|s| {
        let w = World::new();
        // A game that adds a line to its disk each time it runs.
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -autostart ] && echo saved >> \"$2\"; shift; done\n[ -e \"$0.quit\" ] || exec sleep 30\n").unwrap();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        let key = shown(&v)[0].clone();
        let saved = || fs::read_dir(w.place().saves()).into_iter().flatten().flatten().filter_map(|e| fs::read_to_string(e.path().join("x side1.d64")).ok()).collect::<Vec<_>>();
        v.window.global::<Do>().invoke_run(key.as_str().into());
        s.until("VICE saves", || has_saved(&w));
        assert!(saved().is_empty());
        v.window.invoke_close_vice();
        assert_eq!(saved(), ["xsaved\n"]);
        // This time VICE is closed from its own window.
        fs::write(w.at("vice/x64sc.quit"), "").unwrap();
        v.window.global::<Do>().invoke_run(key.as_str().into());
        s.until("second save", || saved() == ["xsaved\nsaved\n"]);
    })
}

#[test]
fn a_tile_without_a_picture_says_why() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb { slow: 100, no_picture: true, ..Default::default() });
        let notes = |v: &View| v.window.get_picks().iter().map(|t| t.note.to_string()).collect::<Vec<_>>();
        s.until("first disk", || !shown(&v).is_empty());
        assert!(notes(&v).iter().all(|n| n.is_empty())); // nothing is coming without an e-mail address
        v.window.invoke_open_settings();
        v.window.invoke_save_email("me@example.org".into());
        v.window.invoke_back();
        assert!(notes(&v).iter().all(|n| n == "Loading…"));
        s.until("CSDb has answered", || notes(&v).iter().all(|n| n == "No screenshot"));
    })
}

#[test]
fn only_releases_on_csdb_link_to_it() {
    on_stage(|s| {
        let w = World::new();
        let mut r = crate::model::merge(vec![super::entry("CSDB-games", "Known/G", 5, "Known", "G", 2026)]).remove(0);
        crate::shelf::star_release(&w.store(), &r).unwrap();
        (r.id, r.key) = (None, "found in the library".into());
        crate::shelf::star_release(&w.store(), &r).unwrap();
        let v = w.open(Csdb::default());
        let all = v.window.get_boxes().row_data(0).unwrap().disks.row_data(0).unwrap();
        v.window.invoke_open(all.id);
        s.run(50);
        let links: Vec<_> = v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).map(|t| (t.key.to_string(), t.on_csdb)).collect();
        assert_eq!(links, [("5".to_string(), true), ("found in the library".to_string(), false)]);
    })
}

#[test]
fn moving_the_folder_takes_everything_and_the_app_carries_on() {
    on_stage(|s| {
        let w = World::new();
        set_contact(&w.store(), "me@example.org").unwrap();
        let v = w.open(Csdb::default());
        s.until("pictures", || !shown(&v).is_empty() && v.window.get_picks().iter().all(|t| t.has_image));
        let (old, before) = (w.place(), shown(&v));
        v.move_to(&w.at("Elsewhere"));
        s.until("the move is over", || !v.window.get_moving());
        assert_eq!(w.place().0, w.at("Elsewhere"));
        assert!(!old.0.exists());
        assert_eq!(w.stored(), before);
        // Both the window and the worker use the new folder from now on.
        v.window.global::<Do>().invoke_star(before[0].as_str().into());
        assert_eq!(w.store().all::<crate::model::Release>("starred release").len(), 1);
        v.window.invoke_another();
        s.until("another disk", || w.stored() != before);
        assert!(!old.0.exists());
    })
}

#[test]
fn missing_collections_are_named_until_the_warning_is_hidden() {
    on_stage(|s| {
        let w = World::new();
        fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"CSDB-demos","absoluteInstallationPath":"Demos"}]"#).unwrap();
        super::touch(&w.at("lib"), ".db/CSDB-demos_db.json");
        fs::write(w.at("lib/.db/CSDB-demos_db.json"), r#"["5.1.1"]"#).unwrap();
        let v = w.open(Csdb::default());
        s.until("the warning", || v.window.get_missing().contains("CSDB-demos"));
        v.window.invoke_hide_missing();
        assert_eq!(v.window.get_missing(), "");
        let v = w.open(Csdb::default());
        s.until("the first look is over", || !shown(&v).is_empty());
        assert_eq!(v.window.get_missing(), "");
    })
}

/// A world that also has demos, two of them on CSDb.
fn with_demos() -> World {
    let w = World::new();
    fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"CSDB-demos","absoluteInstallationPath":"Demos"}]"#).unwrap();
    for f in ["F/Fairlight/Legacy", "F/Fairlight/Leaving Teramis", "D/Dane/Fairlight Tribute"] { super::touch(&w.at("lib/Demos"), &format!("{f}/a.d64")) }
    let known = [("F/Fairlight/Legacy", "Legacy", "Fairlight", 901), ("F/Fairlight/Leaving Teramis", "Leaving Teramis", "Fairlight", 902)].map(|(p, n, g, i)| super::entry("CSDB-demos", p, i, n, g, 1990));
    w.store().add(&crate::capture::Captured { version: "5.0.0".into(), collection: "CSDB-demos".into(), seen: "2025-01-01".into(), entries: known.into() }).unwrap();
    w
}
pub fn typed(v: &View, text: &str) { v.window.set_shelf_search(text.into()); v.window.invoke_search_shelf(text.into()) }
fn found(v: &View) -> Vec<String> { v.window.get_found_lines().iter().map(|l| [l.header, l.group, l.tile.name].concat()).collect() }

#[test]
fn a_search_finds_things_in_the_library_and_runs_them() {
    on_stage(|s| {
        let w = with_demos();
        let v = w.open(Csdb::default());
        typed(&v, "fairlight");
        s.until("results", || found(&v) == ["Groups", "Fairlight", "Items (1)", "Fairlight Tribute"]);
        let line = v.window.get_found_lines().row_data(3).unwrap();
        v.window.global::<Do>().invoke_run(line.tile.key.clone());
        assert_eq!((v.window.get_status().as_str(), v.window.get_playing()), ("Fairlight Tribute", true));
        v.window.global::<Do>().invoke_star(line.tile.key);
        assert!(v.window.get_found_lines().row_data(3).unwrap().tile.starred);
        // What the group made is one click further.
        v.window.global::<Do>().invoke_open_group("Fairlight".into());
        s.until("the group's releases", || group_lines(&v).iter().map(|l| l.tile.name.to_string()).collect::<Vec<_>>() == ["Leaving Teramis", "Legacy"]);
        assert_eq!(v.window.get_page(), Page::Group);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), found(&v).len()), (Page::Found, 4));
        v.close();
    })
}

#[test]
fn a_release_from_the_library_gets_its_picture_and_keeps_its_star() {
    on_stage(|s| {
        let w = with_demos();
        set_contact(&w.store(), "me@example.org").unwrap();
        let csdb = || Csdb { assembly: r#"[{"id":"4711","name":"Fairlight Tribute","group":"Dane","year":0,"category":1}]"#, ..Default::default() };
        let v = w.open(csdb());
        let line = |v: &View| v.window.get_found_lines().iter().find(|l| l.tile.name == "Fairlight Tribute").map(|l| l.tile);
        typed(&v, "fairlight");
        s.until("the result", || line(&v).is_some());
        let key = line(&v).unwrap().key;
        v.window.global::<Do>().invoke_star(key.clone());
        s.until("its picture", || line(&v).is_some_and(|t| t.has_image && t.on_csdb));
        v.close();
        drop(v);
        // The number is remembered, and the star is still on the same thing.
        let v = w.open(csdb());
        typed(&v, "fairlight");
        s.until("the result again", || line(&v).is_some());
        let t = line(&v).unwrap();
        assert!(t.key == key && t.starred && t.on_csdb);
        v.close();
    })
}

#[test]
fn clearing_the_search_brings_back_what_was_open() {
    on_stage(|s| {
        let w = with_demos();
        let v = w.open(Csdb::default());
        // The first disk arrives during a search, and doesn't interrupt it.
        typed(&v, "fair");
        s.until("results and a disk", || !shown(&v).is_empty() && found(&v).len() == 4);
        assert_eq!(v.window.get_page(), Page::Found);
        typed(&v, "");
        assert_eq!(v.window.get_page(), Page::Mixed);
        // Also from further in, and back to a page that isn't a disk.
        v.window.invoke_open_box_page();
        typed(&v, "fairlight");
        v.window.global::<Do>().invoke_open_group("Fairlight".into());
        typed(&v, "");
        assert_eq!(v.window.get_page(), Page::Box);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Mixed);
        // Settings opened before the search and again during it is still one step back.
        v.window.invoke_open_settings();
        typed(&v, "fairlight");
        v.window.invoke_open_settings();
        typed(&v, "");
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Mixed);
    })
}

#[test]
fn moving_the_folder_never_freezes_the_window() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        // The library is still being read.
        let (shared, held) = (v.shared.clone(), mpsc::channel());
        std::thread::spawn(move || { let _busy = shared.busy.lock().unwrap(); held.0.send(()).unwrap(); std::thread::sleep(Duration::from_millis(1500)) });
        held.1.recv().unwrap();
        v.move_to(&w.at("Elsewhere"));
        let mut longest = Duration::ZERO;
        while v.window.get_moving() { let t = Instant::now(); s.run(20); longest = longest.max(t.elapsed()) }
        assert!(longest < Duration::from_millis(700), "{longest:?}");
        assert!(!w.at("home/Documents").join("C64 Disk Box").exists());
    })
}

#[test]
fn csdb_is_not_asked_about_results_that_were_only_typed_past() {
    on_stage(|s| {
        // On a slow computer the pause can be long enough to count as having stopped typing.
        let typed_past = || {
            let w = with_demos();
            set_contact(&w.store(), "me@example.org").unwrap();
            // Keeps these demos off the first disk, which would look them up.
            w.store().put("disc", "5.0.0", &Disc::default()).unwrap();
            let c = Csdb::default();
            let v = w.open(c.clone());
            s.until("first disk", || !w.stored().is_empty());
            let began = Instant::now();
            typed(&v, "leaving");
            s.until("results", || found(&v).contains(&"Leaving Teramis".into()));
            s.run(300);
            if began.elapsed() > Duration::from_millis(600) { v.close(); return false }
            typed(&v, "legacy");
            // However long the next results take.
            s.run_unanswered(1200);
            s.until("a picture", || v.window.get_found_lines().iter().any(|l| l.tile.name == "Legacy" && l.tile.has_image));
            assert!(!c.asked.lock().unwrap().iter().any(|u| u.contains("id=902")));
            v.close();
            true
        };
        assert!((0..8).any(|_| typed_past()), "this computer is too slow to tell");
    })
}

/// A world that also has competitions: four in 2026, one of them small, and an older one.
fn with_competitions() -> World {
    let w = World::new();
    let folders = [("CSDB-games", "Games"), ("CSDB-music", "Music"), ("CSDB-music-year-party-group", "Party")].map(|(n, f)| format!(r#"{{"name":"{n}","absoluteInstallationPath":"{f}"}}"#));
    fs::write(w.at("home/.assembly64/persistent/artifacts.json"), format!("[{}]", folders.join(","))).unwrap();
    let enter = |party: &str, n: usize| for i in 1..=n { let f = w.at("lib/Party").join(party).join(format!("C64 Music/0{i}. Group{i}")); fs::create_dir_all(&f).unwrap(); fs::write(f.join(format!("tune{i}.d64")), format!("{party} {i}")).unwrap() };
    for (p, n) in [("2026/Zoo 2026", 6), ("2026/Arok 2026", 5), ("2026/Tiny 2026", 1), ("2019/Zoo 2019", 2)] { enter(p, n) }
    // The library has the title of one entry.
    super::touch(&w.at("lib"), "Music/D/Dream/tune3.d64");
    fs::write(w.at("lib/Music/D/Dream/tune3.d64"), "2026/Zoo 2026 3").unwrap();
    w
}
fn listed(v: &View) -> Vec<String> { v.window.get_year_lines().iter().map(|l| [l.title, l.more].concat()).collect() }
fn tiles(v: &View) -> Vec<String> { v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).map(|t| t.name.to_string()).collect() }
fn click(v: &View, title: &str) {
    let l = v.window.get_year_lines().iter().chain(v.window.get_found_lines().iter()).find(|l| l.title == title).unwrap();
    v.window.global::<Do>().invoke_open_party(l.party)
}
/// Opens the page once the library has been read.
fn at_competitions(s: &Stage, w: &World) -> Rc<View> {
    let v = w.open(Csdb::default());
    s.until("the box", || v.window.get_boxes().iter().any(|b| b.opens == 1));
    s.until("the first disk", || !shown(&v).is_empty());
    v.window.invoke_open_competitions();
    s.until("this year's", || listed(&v).len() == 3);
    v
}

#[test]
fn competitions_are_shown_a_year_at_a_time_with_small_ones_folded() {
    on_stage(|s| {
        let w = with_competitions();
        let v = at_competitions(s, &w);
        assert_eq!(listed(&v), ["Zoo 2026", "Arok 2026", "1 with fewer than five entries"]);
        v.window.global::<Do>().invoke_show_more();
        assert_eq!(listed(&v).last().unwrap(), "Tiny 2026");
        // The arrow goes past the years with none, and a year of small ones isn't folded.
        assert_eq!((v.window.get_older(), v.window.get_newer()), (2019, 0));
        v.window.invoke_set_year(2019);
        s.until("the older year", || listed(&v) == ["Zoo 2019"]);
        assert_eq!((v.window.get_older(), v.window.get_newer()), (0, 2026));
        // The menu agrees, also once the window has caught up and after the library has been read again.
        s.run(100);
        assert_eq!(v.window.get_year_text(), "2019");
    })
}

#[test]
fn going_back_from_a_competition_returns_to_where_it_was_opened() {
    on_stage(|s| {
        let w = with_competitions();
        let v = at_competitions(s, &w);
        let picks = shown(&v);
        click(&v, "Zoo 2026");
        s.until("its entries and other years", || tiles(&v).len() == 6 && v.window.get_other_years().row_count() == 1);
        v.window.global::<Do>().invoke_open_party(v.window.get_other_years().row_data(0).unwrap().id);
        s.until("the other year", || v.window.get_heading() == "Zoo 2019" && tiles(&v).len() == 2);
        v.window.invoke_back();
        s.until("the first again", || v.window.get_heading() == "Zoo 2026" && tiles(&v).len() == 6);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), listed(&v).len()), (Page::Competitions, 3));
        // From a search it goes back to the results, and clearing the search still leads to the disk.
        let mixed = v.window.get_boxes().iter().find(|b| b.name == "What's new").unwrap().disks.row_data(0).unwrap();
        v.window.invoke_open(mixed.id);
        typed(&v, "zoo");
        s.until("results", || found(&v).len() > 2 && v.window.get_found_lines().row_data(0).unwrap().header == "Competitions (2)");
        click(&v, "Zoo 2019");
        s.until("its entries", || tiles(&v).len() == 2);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Found);
        typed(&v, "");
        assert_eq!((v.window.get_page(), shown(&v)), (Page::Mixed, picks));
        v.window.invoke_star_disc();
        assert_eq!(w.store().all::<Kept>("starred disc").len(), 1);
        assert!(matches!(w.store().all::<Kept>("starred disc")[0].1.what, crate::shelf::What::Mixed(_)));
    })
}

/// The latest update brought five of the six entries in Zoo 2026.
fn with_new_entries() -> World {
    let w = with_competitions();
    let entries = (1..=5).map(|i| super::entry("CSDB-music-year-party-group", &format!("2026/Zoo 2026/C64 Music/0{i}. Group{i}"), 0, &format!("Group{i}"), &format!("Group{i}"), 2026)).map(|e| crate::model::Entry { version: "5.1.2".into(), id: None, ..e }).collect();
    w.store().add(&crate::capture::Captured { version: "5.1.2".into(), collection: "CSDB-music-year-party-group".into(), seen: crate::capture::day(SystemTime::now()), entries }).unwrap();
    w
}

#[test]
fn competitions_with_new_entries_say_so_in_the_list() {
    on_stage(|s| {
        let w = with_new_entries();
        let v = at_competitions(s, &w);
        let new = || v.window.get_year_lines().iter().filter(|l| l.fresh).map(|l| l.title.to_string()).collect::<Vec<_>>();
        assert_eq!(new(), ["Zoo 2026"]);
    })
}

#[test]
fn a_competition_marks_its_new_entries_wherever_it_is_opened() {
    on_stage(|s| {
        let w = with_new_entries();
        let v = at_competitions(s, &w);
        let marked = |from: &str| {
            s.until(from, || v.window.get_heading() == "Zoo 2026" && tiles(&v).len() == 6);
            v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).filter(|t| t.is_new).count()
        };
        click(&v, "Zoo 2026");
        assert_eq!(marked("from the list"), 5);
        v.window.invoke_star_disc();
        let on_shelf = |name: &str| v.window.get_boxes().iter().find(|b| b.name == name).unwrap().disks.iter().find(|d| d.title == "Zoo 2026").unwrap().id;
        for from in ["What's new", "Favourites"] {
            v.window.invoke_open_competitions();
            v.window.set_open_box(from.into());
            v.window.invoke_open(on_shelf(from));
            assert_eq!(marked(from), 5, "{from}");
            // Its box stays open, with the disk pulled out.
            assert_eq!((v.window.get_open_box().as_str(), v.window.get_selected()), (from, on_shelf(from)));
        }
    })
}

#[cfg(unix)]
#[test]
fn an_entry_keeps_its_star_and_save_when_its_title_turns_up() {
    on_stage(|s| {
        let w = with_competitions();
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -autostart ] && echo saved >> \"$2\"; shift; done\nexec sleep 30\n").unwrap();
        // Starred and running before the title is known.
        let v = at_competitions(s, &w);
        let entry = "CSDB-music-year-party-group|2026/Zoo 2026/C64 Music/03. Group3";
        let nobody = w.place().index();
        fs::rename(&nobody, w.at("held")).unwrap();
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        assert_eq!(tiles(&v)[2], "Group3");
        v.window.global::<Do>().invoke_star(entry.into());
        v.window.global::<Do>().invoke_run(entry.into());
        s.until("VICE saves", || has_saved(&w));
        fs::rename(w.at("held"), &nobody).unwrap();
        v.window.invoke_back();
        click(&v, "Zoo 2026");
        s.until("its title", || tiles(&v).len() == 6 && tiles(&v)[2] == "Dream");
        let tile = v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.name == "Dream").unwrap();
        assert!(tile.starred && tile.key != entry && tile.group == "Group3" && tile.place == 3);
        let stars = w.store().all::<crate::model::Release>("starred release");
        assert_eq!((stars.len(), stars[0].1.name.as_str()), (1, "Dream"));
        // The save made while it was changing is the one used next.
        v.window.invoke_close_vice();
        v.window.global::<Do>().invoke_run(tile.key);
        s.until("VICE saves", || has_saved(&w));
        v.window.invoke_close_vice();
        let saves: Vec<PathBuf> = walk(&w.place().saves());
        assert_eq!(saves.len(), 1, "{saves:?}");
        assert_eq!(fs::read_to_string(&saves[0]).unwrap(), "2026/Zoo 2026 3saved\nsaved\n");
    })
}
fn walk(d: &std::path::Path) -> Vec<PathBuf> { fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect() }

#[test]
fn every_tile_says_what_type_it_is_if_that_is_known() {
    on_stage(|s| {
        let w = World::new();
        for (c, n) in [("CSDB-games", 1), ("CSDB-music", 2), ("CSDB-graphics", 3), ("CSDB-demos", 4), ("Something-new", 5)] {
            let r = crate::model::merge(vec![super::entry(c, "Known/G", n, "Known", "G", 2026)]).remove(0);
            crate::shelf::star_release(&w.store(), &r).unwrap();
        }
        let v = w.open(Csdb::default());
        v.window.invoke_open(v.window.get_boxes().row_data(0).unwrap().disks.row_data(0).unwrap().id);
        s.run(50);
        let types: Vec<_> = v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).map(|t| t.kind.to_string()).collect();
        assert_eq!(types, ["Demo", "Game", "Graphics", "Music", ""]);
    })
}

#[cfg(unix)]
const SAVES: &str = "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -autostart ] && echo saved >> \"$2\"; shift; done\nexec sleep 30\n";
const ENTRY: &str = "CSDB-music-year-party-group|2026/Zoo 2026/C64 Music/03. Group3";
/// A tile's key, and whether it has a star.
fn tile(v: &View, name: &str) -> (slint::SharedString, bool) { v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.name == name).map(|t| (t.key, t.starred)).unwrap() }
fn saves(w: &World) -> Vec<String> { let mut all: Vec<_> = walk(&w.place().saves()).iter().map(|p| fs::read_to_string(p).unwrap()).collect(); all.sort(); all }
/// Whether VICE has changed the copy of a disk that it was given.
fn has_saved(w: &World) -> bool { walk(&w.place().vice()).iter().any(|f| fs::read(f.with_extension("before")).is_ok_and(|was| fs::read(f).is_ok_and(|now| now != was))) }
/// Opens the competition while its titles can't be found, does something, and opens it again when they can.
fn before_its_title(s: &Stage, w: &World, v: &View, act: impl FnOnce()) {
    let index = w.place().index();
    fs::rename(&index, w.at("held")).unwrap();
    v.window.invoke_open_competitions();
    click(v, "Zoo 2026");
    s.until("its entries", || tiles(v).len() == 6);
    act();
    s.run(400);
    fs::rename(w.at("held"), &index).unwrap();
    v.window.invoke_back();
    click(v, "Zoo 2026");
    s.until("its title", || tiles(v).len() == 6 && tiles(v)[2] == "Dream");
}

#[cfg(unix)]
#[test]
fn a_title_turning_up_never_costs_an_earlier_save() {
    on_stage(|s| {
        let w = with_competitions();
        fs::write(w.at("vice/x64sc"), SAVES).unwrap();
        let v = at_competitions(s, &w);
        typed(&v, "dream");
        s.until("dream", || found(&v).contains(&"Dream".into()));
        let key = v.window.get_found_lines().iter().find(|l| l.tile.name == "Dream").unwrap().tile.key;
        for _ in 0..2 { v.window.global::<Do>().invoke_run(key.clone()); s.until("VICE saves", || has_saved(&w)); v.window.invoke_close_vice() }
        let earlier = "2026/Zoo 2026 3saved\nsaved\n".to_string();
        assert_eq!(saves(&w), std::slice::from_ref(&earlier));
        // Started afresh, because nobody knew yet that it was the same.
        before_its_title(s, &w, &v, || v.window.global::<Do>().invoke_run(ENTRY.into()));
        s.until("VICE saves", || has_saved(&w));
        v.window.invoke_close_vice();
        assert!(saves(&w).contains(&earlier), "{:?}", saves(&w));
    })
}

#[test]
fn the_file_chosen_runs_even_if_a_title_has_turned_up() {
    on_stage(|s| {
        let w = with_competitions();
        for d in ["lib/Party/2026/Zoo 2026/C64 Music/03. Group3", "lib/Music/D/Dream"] { for f in ["b.prg", "c.prg"] { fs::write(w.at(d).join(f), f).unwrap() } }
        let v = at_competitions(s, &w);
        before_its_title(s, &w, &v, || v.window.global::<Do>().invoke_run(ENTRY.into()));
        v.window.invoke_play_file(2);
        assert_eq!(v.window.get_file_name(), "c.prg");
    })
}

#[cfg(unix)]
#[test]
fn a_save_is_used_again_if_the_other_copy_spells_the_file_differently() {
    on_stage(|s| {
        let w = with_competitions();
        fs::write(w.at("vice/x64sc"), SAVES).unwrap();
        fs::remove_file(w.at("lib/Music/D/Dream/tune3.d64")).unwrap();
        super::touch(&w.at("lib"), "Music/D/Dream/Side/TUNE3.D64");
        fs::write(w.at("lib/Music/D/Dream/Side/TUNE3.D64"), "2026/Zoo 2026 3").unwrap();
        let v = at_competitions(s, &w);
        before_its_title(s, &w, &v, || { v.window.global::<Do>().invoke_run(ENTRY.into()); s.until("VICE saves", || has_saved(&w)); v.window.invoke_close_vice() });
        v.window.global::<Do>().invoke_run(tile(&v, "Dream").0);
        s.until("VICE saves", || has_saved(&w));
        v.window.invoke_close_vice();
        assert_eq!(saves(&w), ["2026/Zoo 2026 3saved\nsaved\n"]);
    })
}

#[cfg(unix)]
#[test]
fn an_entry_keeps_its_star_and_save_when_csdb_names_it() {
    on_stage(|s| {
        let w = with_competitions();
        fs::write(w.at("vice/x64sc"), SAVES).unwrap();
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        let entry = "CSDB-music-year-party-group|2026/Zoo 2026/C64 Music/05. Group5";
        v.window.global::<Do>().invoke_star(entry.into());
        v.window.global::<Do>().invoke_run(entry.into());
        s.until("VICE saves", || has_saved(&w));
        // Now CSDb's results are known.
        let e = crate::csdb::Event { id: 77, name: "Zoo 2026".into(), date: None, entries: vec![crate::csdb::EventEntry { id: 5003, name: "Real".into(), compo: "C64 Music".into(), place: 5, image_url: None }] };
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        w.store().put("event", "77", &serde_json::json!({ "asked": now, "value": e })).unwrap();
        w.store().put("party", "2026|zoo 2026", &77).unwrap();
        v.window.invoke_back();
        click(&v, "Zoo 2026");
        s.until("its title", || tiles(&v).len() == 6 && tiles(&v)[4] == "Real");
        v.window.invoke_close_vice();
        assert!(tile(&v, "Real").1);
        let stars = w.store().all::<crate::model::Release>("starred release");
        assert_eq!((stars.len(), stars[0].1.name.as_str()), (1, "Real"));
        v.window.global::<Do>().invoke_run(tile(&v, "Real").0);
        s.until("VICE saves", || has_saved(&w));
        v.window.invoke_close_vice();
        assert_eq!(saves(&w), ["2026/Zoo 2026 5saved\nsaved\n"]);
    })
}

#[test]
fn titles_turn_up_in_an_open_competition_once_the_library_has_been_read() {
    on_stage(|s| {
        let w = with_competitions();
        let v = at_competitions(s, &w);
        let index = w.place().index();
        fs::rename(&index, w.at("held")).unwrap();
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        s.run(200);
        fs::rename(w.at("held"), &index).unwrap();
        v.report(crate::indexer::Report::Changed(vec![]));
        s.until("its title", || tiles(&v)[2] == "Dream");
    })
}

#[test]
fn a_competition_opens_without_waiting_for_csdb() {
    on_stage(|s| {
        let w = with_competitions();
        set_contact(&w.store(), "me@example.org").unwrap();
        let csdb = Csdb { slow: 1500, ..Default::default() };
        let v = w.open(csdb.clone());
        s.until("the box", || v.window.get_boxes().iter().any(|b| b.opens == 1));
        v.window.invoke_open_competitions();
        s.until("this year's", || listed(&v).len() == 3);
        let asked = || csdb.asked.lock().unwrap().len();
        let before = asked();
        s.until("another request", || asked() > before);
        let t = Instant::now();
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        assert!(t.elapsed() < Duration::from_millis(900), "{:?}", t.elapsed());
    })
}

#[test]
fn the_first_disk_arriving_does_not_take_anyone_off_the_competitions_page() {
    on_stage(|s| {
        let w = with_competitions();
        let v = w.open(Csdb::default());
        v.window.invoke_open_competitions();
        s.until("the first disk", || v.window.get_boxes().iter().any(|b| b.name == "What's new"));
        s.run(100);
        assert_eq!(v.window.get_page(), Page::Competitions);
    })
}

#[test]
fn the_setup_chosen_for_tapes_in_settings_runs_them() {
    on_stage(|s| {
        let w = with_competitions();
        let d = w.at("lib/Party/2026/Zoo 2026/C64 Music/01. Group1");
        fs::remove_file(d.join("tune1.d64")).unwrap();
        fs::write(d.join("tune1.t64"), "tape").unwrap();
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        let run = || { v.window.global::<Do>().invoke_run(tile(&v, "Group1").0); v.window.get_setup().to_string() };
        assert_eq!(run(), "Standard C64");
        assert!(v.window.get_kind_rows().iter().any(|k| k.kind == "Tapes"));
        v.window.invoke_kind_setup("Tapes".into(), "My VICE".into());
        assert_eq!(run(), "My VICE");
    })
}

#[cfg(unix)]
#[test]
fn another_memory_image_can_be_chosen_for_the_same_program() {
    on_stage(|s| {
        let w = with_competitions();
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\necho \"$@\" >> \"$0.log\"\nexec sleep 30\n").unwrap();
        let d = w.at("lib/Party/2026/Zoo 2026/C64 Music/01. Group1");
        fs::remove_file(d.join("tune1.d64")).unwrap();
        for f in ["a.prg", "b.prg"] { fs::write(d.join(f), f).unwrap() }
        for f in ["one.reu", "two.reu"] { fs::write(d.join(f), vec![1; 128 * 1024]).unwrap() }
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        let log = || fs::read_to_string(w.at("vice/x64sc.log")).unwrap_or_default().lines().last().unwrap_or_default().to_string();
        v.window.global::<Do>().invoke_run(tile(&v, "Group1").0);
        s.until("the first", || log().contains("a.prg") && log().contains("one.reu"));
        assert_eq!(v.window.get_memory().iter().collect::<Vec<_>>(), ["one.reu", "two.reu"]);
        v.window.invoke_play_file(1);
        s.until("the other program", || log().contains("b.prg"));
        v.window.invoke_play_memory(1);
        s.until("the other image", || log().contains("b.prg") && log().contains("two.reu"));
        assert_eq!(v.window.get_memory_name(), "two.reu");
    })
}

#[test]
fn a_release_with_only_a_memory_image_says_its_program_is_missing() {
    on_stage(|s| {
        let w = with_competitions();
        for (n, reu) in [(1, true), (2, false)] {
            let d = w.at("lib/Party/2026/Zoo 2026/C64 Music").join(format!("0{n}. Group{n}"));
            fs::remove_file(d.join(format!("tune{n}.d64"))).unwrap();
            if reu { fs::write(d.join("a.reu"), "data").unwrap() }
            // An older version of the app only noted that there was nothing to run.
            w.store().put("empty", &format!("CSDB-music-year-party-group|2026/Zoo 2026/C64 Music/0{n}. Group{n}"), &true).unwrap();
        }
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        let lacks = |n: &str| v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.name == n).map(|t| (t.empty, t.lacks.to_string()));
        s.until("both notes", || lacks("Group1") == Some((true, "Program missing".into())) && lacks("Group2") == Some((true, "No files in Assembly64".into())));
        assert_eq!(lacks("Group4").map(|l| l.0), Some(false));
    })
}

#[test]
fn a_release_says_which_format_it_is_even_if_it_was_checked_before_that_was_noted() {
    on_stage(|s| {
        let w = with_competitions();
        w.store().put("empty", "CSDB-music-year-party-group|2026/Zoo 2026/C64 Music/01. Group1", &false).unwrap();
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        let format = |n: &str| v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.name == n).map(|t| t.format.to_string());
        s.until("the format", || format("Group1").as_deref() == Some("D64"));
    })
}

#[test]
fn adding_a_csdb_link_brings_a_competitions_titles_and_pictures() {
    on_stage(|s| {
        let w = with_competitions();
        set_contact(&w.store(), "me@example.org").unwrap();
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        s.until("its title", || tiles(&v).len() == 6 && tiles(&v)[2] == "Dream");
        assert!(v.window.get_can_link() && !v.window.get_party_on_csdb());
        v.window.global::<Do>().invoke_star(tile(&v, "Dream").0);
        v.window.invoke_add_link("no idea".into());
        assert!(!v.window.get_link_message().is_empty() && v.window.get_can_link());
        v.window.invoke_add_link("3485".into());
        let pictures = || v.window.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).filter(|t| t.has_image).map(|t| t.name.to_string()).collect::<Vec<_>>();
        s.until("pictures", || pictures() == ["Dream", "Real"]);
        assert!(!v.window.get_can_link() && v.window.get_party_on_csdb());
        // The favourite has its picture too.
        assert_eq!(w.store().all::<crate::model::Release>("starred release")[0].1.id, Some(5003));
    })
}

/// Demos and dated games from 1988, and demos from 1990. All of them can be run.
/// The list on a group's or a year's page.
pub fn group_lines(v: &View) -> slint::ModelRc<view::Line> { v.window.get_group_lists().iter().find(|l| l.id == v.window.get_group_list()).map(|l| l.lines).unwrap_or_default() }
fn group_stamp(v: &View) -> i32 { v.window.get_group_lists().iter().find(|l| l.id == v.window.get_group_list()).map_or(0, |l| l.stamp) }
fn with_old_things() -> World {
    let w = World::new();
    let folders = [("CSDB-games", "Games"), ("CSDB-demos-year", "Demos"), ("HVSC-musicians", "Music")].map(|(n, f)| format!(r#"{{"name":"{n}","absoluteInstallationPath":"{f}"}}"#));
    fs::write(w.at("home/.assembly64/persistent/artifacts.json"), format!("[{}]", folders.join(","))).unwrap();
    for n in 0..9 { super::touch(&w.at("lib/Demos"), &format!("1988/Crew {n}/Demo {n}/a.d64")) }
    for n in 0..3 { super::touch(&w.at("lib/Demos"), &format!("1990/Crew {n}/Later {n}/a.d64")) }
    fs::create_dir_all(w.at("lib/Music/B/By")).unwrap();
    for g in ["Alpha", "Amber", "Arrow", "Atlas", "Axiom", "Azure"] {
        for by in ["Triad", "Ikari"] { super::touch(&w.at("lib/Games"), &format!("A/AAAA - AZZZ/{g}/{by}/{g}/a.d64")) }
        fs::write(w.at("lib/Music/B/By").join(format!("{g}.sid")), super::sid(g, "1988 Thalamus")).unwrap()
    }
    w
}
fn at_old_disks(s: &Stage, w: &World) -> Rc<View> {
    let v = w.open(Csdb::default());
    s.until("the first disk", || !shown(&v).is_empty());
    s.until("the years", || v.window.get_old_years().iter().count() == 2);
    s.until("the dates", || crate::index::Index::look_at(&w.place().index()).is_ok_and(|i| i.year_of("Azure").is_some()));
    v.window.invoke_open_old();
    v
}
fn made(v: &View) -> Vec<String> { v.window.get_old_lines().iter().map(|l| l.title.to_string()).collect() }

#[test]
fn an_old_disk_is_made_opened_and_replaced() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        assert!(made(&v).is_empty());
        v.window.invoke_make_old(1988);
        s.until("a disk", || v.window.get_page() == Page::Mixed && shown(&v).len() == 6);
        assert_eq!(v.window.get_old_year(), 1988);
        assert!(v.window.get_picks().iter().all(|p| !p.reason.is_empty()));
        let one = shown(&v);
        v.window.invoke_star_disc();
        v.window.invoke_another();
        s.until("another", || shown(&v).len() == 6 && shown(&v).iter().all(|k| !one.contains(k)));
        assert!(!v.window.get_disc_starred());
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), made(&v)), (Page::Old, vec!["1988".to_string()]));
        // The starred one is still in Favourites. Taking its star off goes to the newer one.
        let kept = v.window.get_boxes().iter().next().unwrap().disks.iter().next().unwrap();
        v.window.invoke_open(kept.id);
        assert_eq!(shown(&v), one);
        let newer: crate::shelf::OldDisk = w.store().get("old disk", "1988").unwrap();
        v.window.invoke_star_disc();
        assert_eq!(shown(&v), newer.releases.iter().map(|r| r.key.clone()).collect::<Vec<_>>());
    })
}

#[test]
fn a_year_can_be_browsed_without_making_a_disk() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_browse_year(1988);
        s.until("the year", || v.window.get_page() == Page::Group && group_lines(&v).iter().count() == 15);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), made(&v)), (Page::Old, vec![]));
    })
}

#[test]
fn the_first_disk_arriving_does_not_take_anyone_off_a_year() {
    on_stage(|s| {
        let w = with_old_things();
        let v = w.open(Csdb::default());
        v.window.invoke_open_old();
        v.window.invoke_browse_year(1988);
        s.until("the first disk", || v.window.get_boxes().iter().any(|b| b.name == "What's new"));
        s.run(100);
        assert_eq!(v.window.get_page(), Page::Group);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Old);
    })
}

#[test]
fn having_no_disks_yet_does_not_take_anyone_off_a_year() {
    on_stage(|s| {
        let w = with_old_things();
        fs::remove_dir_all(w.at("lib")).unwrap();
        let v = w.open(Csdb::default());
        v.window.invoke_open_old();
        v.window.invoke_browse_year(1988);
        s.run(1500);
        assert_eq!(v.window.get_page(), Page::Group);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Old);
    })
}

#[test]
fn a_long_year_shows_the_rest_where_the_list_ended() {
    on_stage(|s| {
        let w = with_old_things();
        for n in 0..200 { super::touch(&w.at("lib/Demos"), &format!("1988/Crowd {n}/Part {n}/a.d64")) }
        let v = at_old_disks(s, &w);
        let names = |v: &View| group_lines(v).iter().filter(|l| l.more.is_empty()).map(|l| l.tile.name.to_string()).collect::<Vec<_>>();
        let more = |v: &View| group_lines(v).iter().map(|l| l.more).filter(|m| !m.is_empty()).count();
        v.window.invoke_browse_year(1988);
        s.until("the year", || names(&v).len() == 200);
        assert_eq!(more(&v), 1);
        let (had, top) = (names(&v), group_stamp(&v));
        v.window.global::<Do>().invoke_show_more();
        s.until("the rest", || names(&v).len() == 215);
        assert_eq!((&names(&v)[..200], more(&v)), (&had[..], 0));
        assert_eq!(group_stamp(&v), top, "it went back to the top");
        // Another kind starts from the beginning again, even if the old row is clicked before its answer comes.
        v.window.invoke_set_group_kind(1);
        v.window.global::<Do>().invoke_show_more();
        s.until("its demos", || names(&v).len() == 209);
        assert!(group_stamp(&v) > top, "it starts half way down");
        v.window.invoke_set_group_kind(0);
        s.until("both", || names(&v).len() == 200 && more(&v) == 1);
        v.close();
    })
}

#[test]
fn surprise_me_prefers_a_year_without_a_disk() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        for n in 1..=2 {
            v.window.invoke_open_old();
            v.window.invoke_surprise();
            s.until("a disk", || made(&v).len() == n && v.window.get_page() == Page::Mixed);
        }
    })
}

#[test]
fn a_finished_old_disk_does_not_interrupt() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_make_old(1988);
        v.window.invoke_open_settings();
        s.until("a disk", || made(&v) == ["1988"]);
        assert_eq!(v.window.get_page(), Page::Settings);
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Old);
        assert!(!v.window.get_busy());
    })
}

#[test]
fn a_saved_old_disk_opens_without_the_drive() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_make_old(1988);
        s.until("a disk", || shown(&v).len() == 6 && v.window.get_page() == Page::Mixed);
        let had = shown(&v);
        v.window.invoke_back();
        fs::rename(w.at("lib"), w.at("away")).unwrap();
        let l = v.window.get_old_lines().iter().next().unwrap();
        v.window.global::<Do>().invoke_open_party(l.party);
        assert_eq!(shown(&v), had);
        v.window.invoke_another();
        assert!(v.window.get_status().contains("drive") && !v.window.get_busy());
        assert_eq!(shown(&v), had);
    })
}

#[test]
fn more_from_a_year_and_every_version_lead_back_to_the_disk() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_make_old(1988);
        s.until("a disk", || shown(&v).len() == 6 && v.window.get_page() == Page::Mixed);
        let had = shown(&v);
        v.window.invoke_open_box_page();
        s.until("the year", || group_lines(&v).iter().count() == 15);
        v.window.invoke_set_group_kind(1);
        s.until("its demos", || group_lines(&v).iter().count() == 9);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), shown(&v)), (Page::Mixed, had.clone()));
        let game = v.window.get_picks().iter().nth(3).unwrap();
        assert_eq!(game.others, 2);
        v.window.global::<Do>().invoke_all_versions(game.name);
        s.until("its versions", || v.window.get_page() == Page::Versions);
        let first = v.window.get_version_rows().iter().next().unwrap().tiles.iter().next().unwrap();
        v.window.global::<Do>().invoke_run(first.key);
        s.until("it runs", || v.window.get_playing());
        v.window.invoke_close_vice();
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), shown(&v)), (Page::Mixed, had));
    })
}

#[test]
fn going_back_from_a_group_returns_to_the_list_it_was_clicked_in() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_make_old(1988);
        s.until("a disk", || shown(&v).len() == 6 && v.window.get_page() == Page::Mixed);
        v.window.invoke_open_box_page();
        v.window.invoke_set_group_kind(1);
        let names = || group_lines(&v).iter().map(|l| l.tile.name.to_string()).collect::<Vec<_>>();
        s.until("the year's demos", || names().len() == 9);
        let (year, group) = (names(), group_lines(&v).iter().next().unwrap().tile.group);
        let heading = v.window.get_group_heading();
        v.window.global::<Do>().invoke_open_group(group.clone());
        s.until("the group's releases", || !names().is_empty() && group_lines(&v).iter().all(|l| l.tile.group == group));
        assert_eq!((v.window.get_group_heading(), v.window.get_group_kind()), (group, 0));
        v.window.invoke_back();
        s.until("the year again", || names() == year);
        assert_eq!((v.window.get_group_heading(), v.window.get_group_kind()), (heading, 1));
        v.window.invoke_back();
        assert_eq!(v.window.get_page(), Page::Mixed);
    })
}

#[test]
fn old_disks_are_on_the_shelf_after_a_restart() {
    on_stage(|s| {
        let w = with_old_things();
        let on_shelf = |v: &View| v.window.get_boxes().iter().any(|b| b.opens == 2);
        let v = at_old_disks(s, &w);
        v.close();
        drop(v);
        // Nothing has changed, so nothing is read.
        let v = w.open(Csdb::default());
        s.until("the box", || on_shelf(&v));
        v.window.invoke_open_old();
        v.window.invoke_make_old(1988);
        s.until("a disk", || made(&v) == ["1988"]);
        v.close();
        drop(v);
        fs::rename(w.at("lib"), w.at("away")).unwrap();
        fs::remove_file(w.place().index()).unwrap();
        let v = w.open(Csdb::default());
        assert!(on_shelf(&v) && made(&v) == ["1988"]);
    })
}

#[test]
fn failing_to_make_a_disk_leaves_the_running_game_its_buttons() {
    on_stage(|s| {
        let w = with_old_things();
        let v = at_old_disks(s, &w);
        v.window.invoke_make_old(1988);
        s.until("a disk", || shown(&v).len() == 6 && v.window.get_page() == Page::Mixed);
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        assert!(v.window.get_playing());
        fs::rename(w.at("lib"), w.at("away")).unwrap();
        v.window.invoke_another();
        assert!(v.window.get_status().contains("drive") && v.window.get_playing());
        v.window.invoke_close_vice();
        assert!(!v.window.get_playing());
    })
}

/// VICE that answers its monitor, and writes down how it was started and what it was asked.
const LISTENS: &str = r#"#!/usr/bin/perl
use IO::Socket::INET; use IO::Handle;
open(my $log, ">>", "$0.log"); $log->autoflush(1);
print $log "started @ARGV\n";
my ($port) = "@ARGV" =~ /127\.0\.0\.1:(\d+)/;
my $s = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => $port, Listen => 5, ReuseAddr => 1) or die;
my $c = $s->accept; $c->autoflush(1);
while (<$c>) { print $log $_; close $s if /MonitorServer/; print $c "(C:\$e5cf) " unless /^x$/ }
"#;
#[cfg(unix)]
#[test]
fn a_vice_that_something_else_controls_is_closed_and_the_user_is_told() {
    on_stage(|s| {
        let w = World::new();
        fs::write(w.at("vice/x64sc"), LISTENS.replace("$c->autoflush(1);", "close $c; close $s; sleep 30;")).unwrap();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        assert!(v.window.get_playing());
        s.until("it to close", || !v.window.get_playing());
        assert!(v.window.get_status().contains("Another program"), "{}", v.window.get_status());
    })
}

/// Six intros by six groups.
fn at_the_show(s: &Stage, w: &World, seconds: u64) -> Rc<View> {
    fs::write(w.at("home/.assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"},{"name":"CSDB-intros","absoluteInstallationPath":"Intros"}]"#).unwrap();
    for n in 0..6 { fs::create_dir_all(w.at(&format!("lib/Intros/G/Group {n}"))).unwrap(); fs::write(w.at(&format!("lib/Intros/G/Group {n}/i{n}.prg")), format!("intro {n}")).unwrap() }
    fs::write(w.at("vice/x64sc"), LISTENS).unwrap();
    w.store().put("settings", "show seconds", &seconds).unwrap();
    let v = w.open(Csdb::default());
    s.until("the box", || v.window.get_boxes().iter().any(|b| b.opens == 3));
    s.until("all of them", || v.window.get_show_summary().starts_with("6 intros"));
    v.window.invoke_open_show();
    v
}
fn watched(v: &View) -> Vec<String> { v.window.get_watched_lines().iter().map(|l| l.tile.name.to_string()).collect() }
fn said_to_vice(w: &World, what: &str) -> usize { fs::read_to_string(w.at("vice/x64sc.log")).unwrap_or_default().lines().filter(|l| l.starts_with(what)).count() }

#[test]
fn a_show_goes_on_by_itself_in_one_vice() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 1);
        v.window.invoke_play_show();
        s.until("three intros", || watched(&v).len() == 3);
        assert_eq!((said_to_vice(&w, "started"), said_to_vice(&w, "autostart")), (1, 2));
        // It carries on behind another page.
        v.window.invoke_open_settings();
        s.until("another", || watched(&v).len() > 3);
        assert!(v.window.get_showing() && v.window.get_page() == Page::Settings);
        assert!(!v.window.get_drive_shown(), "an intro comes without a disk");
        v.window.invoke_close_vice();
        assert!(!v.window.get_showing() && v.window.get_status().is_empty());
        let had = watched(&v).len();
        s.run(1500);
        assert_eq!(watched(&v).len(), had);
        // What has been seen is remembered, so the next show has something else.
        let seen = watched(&v);
        drop(v);
        let v = at_the_show(s, &w, 60);
        assert_eq!(v.window.get_show_time(), "60 seconds");
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        assert!(!seen.contains(&watched(&v)[0]));
        v.close();
    })
}

#[test]
fn vice_is_dark_while_a_show_changes_intros() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 1);
        fs::write(w.at("vice/x64sc"), LISTENS.replace("while (<$c>) {", "while (<$c>) { print $c \"$1=70\\n\" if /resourceget \"(\\w+)\"/;")).unwrap();
        v.window.invoke_play_show();
        s.until("two intros", || watched(&v).len() == 2);
        v.close();
        let log = fs::read_to_string(w.at("vice/x64sc.log")).unwrap();
        let changes: Vec<&str> = log.lines().filter(|l| l.starts_with("autostart") || l.contains("Contrast\" \"0\"") || l.contains("Contrast\" \"70\"")).map(|l| l.split_once(' ').unwrap()).map(|(a, b)| if a == "autostart" { a } else { b }).collect();
        assert_eq!(changes, ["\"VICIIColorContrast\" \"0\"", "autostart", "\"VICIIColorContrast\" \"70\""], "{log}");
    })
}

#[test]
fn staying_keeps_an_intro_until_next() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 1);
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        v.window.invoke_stay();
        s.run(1600);
        assert_eq!(watched(&v).len(), 1);
        // Clicking twice goes on by one.
        w.store().put("settings", "show seconds", &60).unwrap();
        v.window.invoke_next_intro();
        v.window.invoke_next_intro();
        s.until("the next", || watched(&v).len() == 2);
        s.run(700);
        assert!(watched(&v).len() == 2 && !v.window.get_staying());
        // Asked for while one is on its way, it is that one that stays.
        v.window.invoke_next_intro();
        v.window.invoke_stay();
        s.until("another", || watched(&v).len() == 3);
        assert!(v.window.get_staying());
        v.close();
    })
}

#[test]
fn running_something_else_ends_the_show() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 1);
        v.window.invoke_play_show();
        s.until("two intros", || watched(&v).len() == 2);
        // One that was missed is starred, and run by itself.
        let missed = v.window.get_watched_lines().row_data(1).unwrap().tile;
        v.window.global::<Do>().invoke_star(missed.key.clone());
        assert!(v.window.get_watched_lines().row_data(1).unwrap().tile.starred);
        v.window.global::<Do>().invoke_run(missed.key);
        assert!(!v.window.get_showing() && v.window.get_playing());
        assert_eq!(v.window.get_status(), missed.name);
        s.run(1500);
        assert_eq!((watched(&v).len(), said_to_vice(&w, "started")), (2, 2));
        let log = fs::read_to_string(w.at("vice/x64sc.log")).unwrap();
        assert!(log.lines().rfind(|l| l.starts_with("started")).unwrap().contains(&format!("{}.prg", missed.name)), "{log}");
        v.close();
    })
}

#[cfg(unix)]
fn at_the_show_on(s: &Stage, w: &World, a: &crate::ultimate::Address, seconds: u64) -> Rc<View> {
    crate::ultimate::save(&w.store(), Some(a)).unwrap();
    crate::vice::choose_for_kind(&w.store(), crate::model::Kind::Intro, "Ultimate 64").unwrap();
    at_the_show(s, w, seconds)
}

#[cfg(unix)]
#[test]
fn a_show_goes_on_by_itself_on_the_ultimate_until_stop() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        let v = at_the_show_on(s, &w, &m.address, 1);
        v.window.invoke_play_show();
        s.until("three intros", || watched(&v).len() == 3);
        let sent: Vec<String> = m.did().into_iter().map(|d| { assert_eq!(d.0, "POST runners:run_prg"); String::from_utf8(d.1).unwrap() }).collect();
        // What it runs is what the page says, oldest first here.
        assert_eq!(sent, watched(&v).iter().rev().map(|n| n.replace('i', "intro ").replace(".prg", "")).collect::<Vec<_>>());
        v.window.invoke_close_vice();
        s.run(1500);
        assert_eq!((m.told().len(), m.told().last().unwrap().as_str()), (4, "PUT machine:reboot"));
        assert!(!v.window.get_showing() && !v.window.get_playing() && said_to_vice(&w, "started") == 0);
    })
}

#[cfg(unix)]
#[test]
fn a_show_the_ultimate_cannot_start_runs_in_one_vice_and_says_why() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show_on(s, &w, &super::ultimate::nobody(), 1);
        v.window.invoke_play_show();
        s.until("two intros", || watched(&v).len() == 2);
        assert_eq!((said_to_vice(&w, "started"), said_to_vice(&w, "autostart")), (1, 1));
        assert!(v.window.get_status().contains("isn't answering"), "{}", v.window.get_status());
        v.close();
    })
}

#[cfg(unix)]
#[test]
fn a_show_stopped_while_its_first_intro_is_on_its_way_leaves_nothing_running() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { slow: 400, ..Default::default() }.on());
        let v = at_the_show_on(s, &w, &m.address, 60);
        v.window.invoke_play_show();
        // After it was found, and before the intro was taken.
        s.run(600);
        assert!(watched(&v).is_empty() && v.window.get_showing());
        v.window.invoke_close_vice();
        s.run(1500);
        assert_eq!(m.told().last().map(String::as_str), Some("PUT machine:reboot"));
        assert!(!v.window.get_showing() && watched(&v).is_empty());
    })
}

#[cfg(unix)]
#[test]
fn a_show_ends_if_the_ultimate_goes_away_but_not_if_it_is_soon_back() {
    on_stage(|s| {
        use std::sync::atomic::Ordering::SeqCst;
        let off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (w, m) = (World::new(), Pretend { off: off.clone(), ..Default::default() }.on());
        let v = at_the_show_on(s, &w, &m.address, 60);
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        off.store(true, SeqCst);
        v.window.invoke_next_intro();
        s.run(1200);
        off.store(false, SeqCst);
        s.until("the next", || watched(&v).len() == 2);
        off.store(true, SeqCst);
        v.window.invoke_next_intro();
        s.run(9000);
        s.until("the end", || !v.window.get_showing());
        // Stopping it goes wrong too, but why it ended still has to be there.
        s.until("the rest", || v.window.get_status().contains("may still be running"));
        assert!(v.window.get_status().contains("The show has ended"), "{}", v.window.get_status());
        assert_eq!(said_to_vice(&w, "started"), 0);
    })
}

#[cfg(unix)]
#[test]
fn quitting_during_a_show_leaves_the_intro_running_on_the_ultimate() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        let v = at_the_show_on(s, &w, &m.address, 60);
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        v.close();
        s.run(300);
        assert_eq!(m.told(), ["POST runners:run_prg"]);
    })
}

#[test]
fn closing_vices_window_ends_the_show() {
    on_stage(|s| {
        let w = World::new();
        fs::create_dir_all(w.at("vice")).unwrap();
        let v = at_the_show(s, &w, 60);
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\nsleep 1\n").unwrap();
        v.window.invoke_play_show();
        s.until("an intro", || v.window.get_showing() && watched(&v).len() == 1);
        s.until("the end", || !v.window.get_showing());
        assert!(!v.window.get_playing());
    })
}

#[test]
fn unplugging_the_drive_ends_the_show_and_says_why() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 60);
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        fs::rename(w.at("lib"), w.at("away")).unwrap();
        v.window.invoke_next_intro();
        s.until("the end", || !v.window.get_showing());
        assert!(v.window.get_status().contains("drive") && !v.window.get_playing());
    })
}

#[test]
fn next_waits_for_a_vice_that_is_still_starting() {
    on_stage(|s| {
        let w = World::new();
        let v = at_the_show(s, &w, 60);
        fs::write(w.at("vice/x64sc"), LISTENS.replace("use IO::Socket::INET; use IO::Handle;", "use IO::Socket::INET; use IO::Handle; sleep 3;")).unwrap();
        v.window.invoke_play_show();
        s.until("an intro", || watched(&v).len() == 1);
        v.window.invoke_next_intro();
        s.until("the next", || watched(&v).len() == 2);
        assert!(v.window.get_showing());
        v.close();
    })
}

#[test]
fn a_disk_shows_which_of_its_releases_contain_ai() {
    on_stage(|s| {
        let w = World::new();
        set_contact(&w.store(), "me@example.org").unwrap();
        let v = w.open(Csdb::default());
        s.until("first disk, with its pictures", || !shown(&v).is_empty() && v.window.get_picks().iter().all(|t| t.has_image));
        // Until nothing else draws it again.
        s.run(500);
        let drawn = |ai: bool| {
            v.window.set_picks(slint::ModelRc::new(slint::VecModel::from(v.window.get_picks().iter().map(|mut t| { t.ai = ai; t }).collect::<Vec<_>>())));
            s.picture()
        };
        let without = drawn(false);
        assert!(without == drawn(false), "it looks the same each time");
        assert!(without != drawn(true), "nothing says that they contain AI");
        v.close();
    })
}

#[test]
fn a_list_says_what_contains_ai_on_the_picture_or_beside_the_buttons_without_one() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.set_page(Page::Group);
        s.run(500);
        // How far across the window the label is.
        let label = |has_image: bool| {
            let drawn = |ai: bool| {
                let mut line = view::Line { big: has_image, ..Default::default() };
                (line.tile.name, line.tile.ai, line.tile.has_image) = ("Legacy".into(), ai, has_image);
                v.window.set_group_lists(slint::ModelRc::new(slint::VecModel::from(vec![view::GroupList { id: v.window.get_group_list(), stamp: 0, lines: slint::ModelRc::new(slint::VecModel::from(vec![line])) }])));
                s.picture()
            };
            let (without, with) = (drawn(false), drawn(true));
            let changed = || without.iter().zip(&with).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at % 1200);
            (changed().min().expect("nothing says that it contains AI"), changed().max().unwrap())
        };
        let (from, to) = label(true);
        assert!(from >= 252 && to < 412, "on the picture, not from {from} to {to}");
        assert!(label(false).0 > 900, "beside the buttons");
        v.close();
    })
}

/// Everything is set to run on this Ultimate, and VICE writes down that it was started.
#[cfg(unix)]
fn for_the_ultimate(w: &World, a: &crate::ultimate::Address) {
    fs::write(w.at("vice/x64sc"), "#!/bin/sh\necho \"$@\" >> \"$0.log\"\nexec sleep 30\n").unwrap();
    crate::ultimate::save(&w.store(), Some(a)).unwrap();
    for k in crate::model::Kind::ALL { crate::vice::choose_for_kind(&w.store(), k, "Ultimate 64").unwrap() }
}
#[cfg(unix)]
fn in_vice(w: &World) -> usize { fs::read_to_string(w.at("vice/x64sc.log")).unwrap_or_default().lines().count() }
#[cfg(unix)]
fn run_first(s: &Stage, w: &World) -> Rc<View> {
    let v = w.open(Csdb::default());
    s.until("first disk", || !shown(&v).is_empty());
    v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
    v
}

#[cfg(unix)]
#[test]
fn a_game_runs_on_the_ultimate_with_its_disks_until_stop() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        for f in walk(&w.at("lib/Games")) { fs::write(&f, f.file_name().unwrap().as_encoded_bytes()).unwrap() }
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("the first side", || m.did() == [("run disk".into(), b"x side1.d64".to_vec())] && v.window.get_status().contains("aren't kept"));
        assert!(v.window.get_playing() && v.window.get_setup() == "Ultimate 64");
        v.window.invoke_play_file(1);
        s.until("the second side", || m.did().len() == 2);
        assert_eq!(m.did()[1], ("POST drives/a:mount?type=d64".into(), b"x side2.d64".to_vec()));
        v.window.invoke_close_vice();
        // A plain reset would start a cartridge again.
        s.until("the reset", || m.told().last().unwrap() == "PUT machine:reboot");
        assert!(!v.window.get_playing() && v.window.get_status().is_empty());
        assert_eq!((m.told().len(), in_vice(&w)), (3, 0));
        assert!(saves(&w).is_empty());
    })
}

#[cfg(unix)]
#[test]
fn without_an_answer_it_runs_in_vice_and_says_why() {
    on_stage(|s| {
        let w = World::new();
        for_the_ultimate(&w, &super::ultimate::nobody());
        let v = run_first(s, &w);
        s.until("VICE", || in_vice(&w) == 1);
        let bar = v.window.get_status();
        assert!(bar.contains("isn't answering") && bar.contains("VICE") && v.window.get_playing(), "{bar}");
        assert_eq!(v.window.get_setup(), "Standard C64");
        // It is tried again the next time.
        assert_eq!(v.window.get_kind_rows().iter().find(|k| k.kind == crate::model::Kind::Game.label()).unwrap().setup, "Ultimate 64");
        // Another setup can be chosen for this.
        assert_eq!(v.window.get_vice_setups().iter().collect::<Vec<_>>(), ["Standard C64", "My VICE"]);
        v.window.invoke_choose_instead("My VICE".into());
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        s.until("VICE again", || in_vice(&w) == 2);
        assert_eq!((v.window.get_setup().as_str(), v.window.get_instead().as_str()), ("My VICE", "My VICE"));
    })
}

#[cfg(unix)]
#[test]
fn what_the_ultimate_refuses_runs_in_vice() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { refuses: "run_prg", ..Default::default() }.on());
        for f in walk(&w.at("lib/Games")) { if f.ends_with("extra.d64") { fs::rename(&f, f.with_extension("prg")).unwrap() } else { fs::rename(&f, f.with_extension("t64")).unwrap() } }
        for_the_ultimate(&w, &m.address);
        crate::vice::choose_for_tapes(&w.store(), "Ultimate 64").unwrap();
        // Known beforehand, so it isn't even asked.
        let v = run_first(s, &w);
        s.until("VICE", || in_vice(&w) == 1);
        assert!(v.window.get_status().contains("can't use this file"), "{}", v.window.get_status());
        // The program is one that only the Ultimate can say no to.
        v.window.invoke_play_file(2);
        s.until("VICE again", || in_vice(&w) == 2);
        assert!(v.window.get_status().contains("can't use this file") && v.window.get_playing());
    })
}

#[cfg(unix)]
#[test]
fn a_memory_image_goes_to_the_ultimate_and_to_vice_if_that_fails() {
    on_stage(|s| {
        let (w, m, bad) = (with_competitions(), Pretend::default().on(), Pretend { refuses: "run_prg", ..Default::default() }.on());
        let d = w.at("lib/Party/2026/Zoo 2026/C64 Music/01. Group1");
        fs::remove_file(d.join("tune1.d64")).unwrap();
        fs::write(d.join("a.prg"), "a").unwrap();
        fs::write(d.join("one.reu"), vec![1; 128 * 1024]).unwrap();
        for_the_ultimate(&w, &m.address);
        let v = at_competitions(s, &w);
        click(&v, "Zoo 2026");
        s.until("its entries", || tiles(&v).len() == 6);
        v.window.global::<Do>().invoke_run(tile(&v, "Group1").0);
        s.until("the program", || v.window.get_status().contains("on your Ultimate"));
        assert!(m.did().contains(&("fill memory".into(), vec![1; 128 * 1024])) && in_vice(&w) == 0);
        crate::ultimate::save(&w.store(), Some(&bad.address)).unwrap();
        v.window.global::<Do>().invoke_run(tile(&v, "Group1").0);
        s.until("VICE", || in_vice(&w) == 1);
        assert!(fs::read_to_string(w.at("vice/x64sc.log")).unwrap().contains("one.reu"));
    })
}

#[cfg(unix)]
#[test]
fn stopping_while_the_ultimate_is_looked_for_starts_nothing() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { slow: 300, ..Default::default() }.on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        assert!(!v.window.get_status().is_empty(), "the bar says that it is looking");
        v.window.invoke_close_vice();
        s.run(1000);
        assert_eq!((m.told().len(), in_vice(&w), v.window.get_status().as_str()), (0, 0, ""));
    })
}

#[cfg(unix)]
#[test]
fn the_ultimate_works_without_vice() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        for_the_ultimate(&w, &m.address);
        fs::remove_dir_all(w.at("vice")).unwrap();
        let v = run_first(s, &w);
        s.until("the disk", || m.told() == ["run disk"]);
        v.close();
        s.run(300);
        // Closing the app doesn't end a demo on another machine.
        assert_eq!(m.told(), ["run disk"]);
    })
}

#[cfg(unix)]
#[test]
fn vice_stays_shut_if_the_game_may_be_running_on_the_ultimate() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { dies: true, ..Default::default() }.on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("the news", || v.window.get_status().contains("stopped answering"));
        s.run(200);
        assert_eq!((in_vice(&w), v.window.get_playing()), (0, true));
        // So it can still be stopped.
        v.window.invoke_close_vice();
        s.until("the reset", || m.told().last().unwrap() == "PUT machine:reboot");
    })
}

#[cfg(unix)]
#[test]
fn a_stop_that_does_not_get_through_can_be_tried_again_once() {
    on_stage(|s| {
        use std::sync::atomic::Ordering::SeqCst;
        let off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (w, m) = (World::new(), Pretend { off: off.clone(), ..Default::default() }.on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        let stop = || { v.window.invoke_close_vice(); s.until("the news", || v.window.get_status().contains("may still be running")) };
        s.until("the disk", || v.window.get_status().contains("aren't kept"));
        off.store(true, SeqCst);
        stop();
        assert!(v.window.get_on_ultimate(), "the button still says Stop");
        off.store(false, SeqCst);
        v.window.invoke_close_vice();
        s.until("the reset", || m.told().last().unwrap() == "PUT machine:reboot");
        // One that is switched off for good can be dismissed.
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        s.until("the disk again", || v.window.get_status().contains("aren't kept"));
        off.store(true, SeqCst);
        stop();
        stop();
        assert!(!v.window.get_on_ultimate(), "the button says OK");
        v.window.invoke_close_vice();
        s.run(500);
        assert_eq!(v.window.get_status(), "");
    })
}

#[cfg(unix)]
#[test]
fn vice_starts_with_the_first_disk_even_if_another_was_asked_for_meanwhile() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { slow: 300, refuses: "run_prg", ..Default::default() }.on());
        for f in walk(&w.at("lib/Games")) { fs::rename(&f, f.with_extension("d81")).unwrap() }
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("sending", || v.window.get_status().contains("sending"));
        v.window.invoke_play_file(1);
        s.until("VICE", || in_vice(&w) == 1);
        s.run(1500);
        let log = fs::read_to_string(w.at("vice/x64sc.log")).unwrap();
        assert!(log.split("-autostart").nth(1).unwrap().contains("side1.d81"), "{log}");
        assert_eq!((v.window.get_file_index(), m.told().iter().filter(|t| t.contains("mount")).count()), (0, 1));
    })
}

#[cfg(unix)]
#[test]
fn the_reason_for_using_vice_stays_in_the_bar() {
    on_stage(|s| {
        // Stopping the one before goes wrong, but that is old news by then.
        let (w, m) = (World::new(), Pretend { refuses: "reboot", ..Default::default() }.on());
        for f in walk(&w.at("lib/Games")) { if f.ends_with("extra.d64") { fs::rename(&f, f.with_extension("t64")).unwrap() } }
        for_the_ultimate(&w, &m.address);
        crate::vice::choose_for_tapes(&w.store(), "Ultimate 64").unwrap();
        let v = run_first(s, &w);
        s.until("the disk", || v.window.get_status().contains("aren't kept"));
        v.window.invoke_play_file(2);
        s.until("VICE", || in_vice(&w) == 1);
        s.run(300);
        assert!(v.window.get_status().contains("VICE"), "{}", v.window.get_status());
    })
}

#[cfg(unix)]
#[test]
fn old_saves_set_aside_are_mentioned_even_if_vice_takes_over() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -autostart ] && echo saved >> \"$2\"; shift; done\nexec sleep 30\n").unwrap();
        let v = run_first(s, &w);
        s.until("a save", || has_saved(&w));
        v.window.invoke_close_vice();
        for f in walk(&w.at("lib/Games")) { fs::write(&f, "newer").unwrap() }
        // It is there, but can't be sent a disk.
        for_the_ultimate(&w, &crate::ultimate::Address { dma: super::ultimate::nobody().dma, ..m.address.clone() });
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        s.until("VICE", || in_vice(&w) == 1);
        let bar = v.window.get_status();
        assert!(bar.contains("DMA service") && bar.contains("set aside"), "{bar}");
    })
}

#[cfg(unix)]
#[test]
fn a_disk_that_will_not_go_in_is_not_shown_as_in() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { refuses: "mount", ..Default::default() }.on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("the disk", || v.window.get_status().contains("aren't kept"));
        v.window.invoke_play_file(1);
        s.until("the news", || v.window.get_status().contains("Couldn't change the disk"));
        assert_eq!((v.window.get_file_index(), v.window.get_playing()), (0, true));
    })
}

#[cfg(unix)]
#[test]
fn running_something_else_while_the_ultimate_is_looked_for_starts_only_that() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend { slow: 200, ..Default::default() }.on());
        for f in walk(&w.at("lib/Games")) { fs::write(&f, f.strip_prefix(w.at("lib/Games")).unwrap().as_os_str().as_encoded_bytes()).unwrap() }
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        v.window.global::<Do>().invoke_run(shown(&v)[1].as_str().into());
        s.run(1200);
        let game = format!("Game{}/", shown(&v)[1].trim_start_matches(|c: char| !c.is_ascii_digit()));
        assert_eq!((m.told(), in_vice(&w)), (vec!["run disk".to_string()], 0));
        assert!(m.did()[0].1.starts_with(game.as_bytes()), "{game} {}", String::from_utf8_lossy(&m.did()[0].1));
    })
}

#[cfg(unix)]
#[test]
fn an_ultimate_that_is_off_is_not_waited_for_again_and_is_used_once_it_is_back() {
    on_stage(|s| {
        let off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (w, m) = (World::new(), Pretend { off: off.clone(), ..Default::default() }.on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("VICE", || in_vice(&w) == 1);
        let run = || v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        run();
        // At once, and it still says why.
        assert!(v.window.get_playing() && v.window.get_status().contains("isn't answering"), "{}", v.window.get_status());
        off.store(false, std::sync::atomic::Ordering::SeqCst);
        s.until("the Ultimate", || { if m.told().is_empty() { run(); s.run(300) } m.told() == ["run disk"] });
    })
}

#[cfg(unix)]
#[test]
fn saving_the_address_says_if_nothing_is_set_to_use_it() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        v.window.invoke_save_ultimate("127.0.0.1".into(), "".into());
        s.until("the note", || v.window.get_ultimate_message().contains("Nothing is set to run on it"));
        v.window.invoke_kind_setup("Demos".into(), "Ultimate 64".into());
        v.window.invoke_save_ultimate("127.0.0.1".into(), "".into());
        s.until("an answer", || v.window.get_ultimate_message().starts_with("Saved, "));
        assert!(!v.window.get_ultimate_message().contains("Nothing is set"));
    })
}

#[cfg(unix)]
#[test]
fn removing_the_address_and_saving_it_again_keeps_what_was_set_to_use_it() {
    on_stage(|s| {
        let w = World::new();
        for_the_ultimate(&w, &super::ultimate::nobody());
        crate::vice::choose_for_kind(&w.store(), crate::model::Kind::Game, "My VICE").unwrap();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.invoke_open_settings();
        let save = |host: &str| { v.window.invoke_save_ultimate(host.into(), "".into()); s.until("the answer", || !v.window.get_ultimate_message().contains('…')); s.run(300) };
        save("127.0.0.1");
        let (before, rows) = (s.picture(), || v.window.get_kind_rows().iter().map(|k| k.setup.to_string()).collect::<Vec<_>>());
        let was = rows();
        save("");
        assert!(!rows().contains(&"Ultimate 64".to_string()));
        save("127.0.0.1");
        assert_eq!(rows(), was);
        // The menus show it too.
        assert!(s.picture() == before);
    })
}

// Just released

fn fresh_tiles(v: &View) -> Vec<crate::view::Tile> { v.window.get_fresh_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).collect() }
/// How often Assembly64's server was asked for something.
fn asked(c: &Csdb, what: &str) -> usize { c.asked.lock().unwrap().iter().filter(|u| u.contains(what)).count() }
fn at_just_released(s: &Stage, w: &World, c: &Csdb) -> Rc<View> {
    let v = w.open(c.clone());
    s.until("first disk", || !shown(&v).is_empty());
    v.window.invoke_open_fresh();
    s.until("the list", || !v.window.get_fresh_busy() && !fresh_tiles(&v).is_empty());
    v
}
fn with_fresh(slow: u64) -> Csdb { Csdb { fresh: 60, slow, ..Default::default() } }

#[test]
fn just_released_shows_what_the_update_lacks_by_the_day_it_was_added() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        let headers = || v.window.get_fresh_rows().iter().map(|r| r.header.to_string()).filter(|h| !h.is_empty()).collect::<Vec<_>>();
        assert_eq!((v.window.get_page(), fresh_tiles(&v).len(), headers()), (Page::Fresh, 50, vec!["Added 1 Jan 2027".to_string(), "Added 30 Dec 2026".into()]));
        let (old, ai) = (fresh_tiles(&v)[0].clone(), fresh_tiles(&v)[1].clone());
        assert_eq!((old.date.as_str(), old.ai, ai.ai), ("1 Jul 1989", false, true));
        v.window.global::<Do>().invoke_show_more();
        s.until("the rest", || fresh_tiles(&v).len() == 60);
        assert!(!v.window.get_fresh_rows().iter().any(|r| r.more));
        // Only demos, which are every other one.
        v.window.invoke_set_fresh_kind(1);
        assert_eq!(fresh_tiles(&v).len(), 30);
        // Looking again soon asks for nothing.
        v.window.invoke_open_settings();
        v.window.invoke_open_fresh();
        s.run(300);
        assert_eq!(asked(&c, "/aql/"), 2);
    })
}

#[test]
fn a_list_that_cannot_be_checked_stays_and_says_why() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        c.trouble.store(true, std::sync::atomic::Ordering::SeqCst);
        v.window.invoke_check_fresh();
        s.until("an answer", || !v.window.get_fresh_busy());
        assert_eq!(fresh_tiles(&v).len(), 50);
        assert!(v.window.get_fresh_summary().contains("it is down"), "{}", v.window.get_fresh_summary());
    })
}

#[test]
fn something_just_released_is_fetched_once_and_runs_even_without_the_drive() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        fs::rename(w.at("lib"), w.at("unplugged")).unwrap();
        v.window.global::<Do>().invoke_run("600".into());
        s.until("it runs", || v.window.get_playing());
        assert_eq!((v.window.get_disks().row_count(), v.window.get_fetching()), (2, false));
        s.until("its format", || fresh_tiles(&v)[0].format == "D64");
        // Its disks can be put in order like any others.
        v.window.invoke_fix_disks();
        v.window.invoke_toggle_disk(0);
        v.window.invoke_save_disks(false);
        assert_eq!(w.store().get::<Vec<PathBuf>>("disks", "600"), Some(vec!["x side2.d64".into()]));
        s.until("it runs again", || v.window.get_playing() && v.window.get_disks().row_count() == 1);
        assert_eq!((asked(&c, "/entries/"), asked(&c, "/bin/")), (1, 2));
        v.window.invoke_close_vice();
    })
}

#[test]
fn stopping_while_it_is_being_fetched_starts_nothing() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(150));
        let v = at_just_released(s, &w, &c);
        v.window.global::<Do>().invoke_run("600".into());
        assert!(v.window.get_fetching() && v.window.get_status().contains("Getting New 600"), "{}", v.window.get_status());
        s.until("the first file", || asked(&c, "/bin/") > 0);
        assert_eq!((v.window.get_drive_shown(), v.window.get_in_drive().as_str()), (true, ""), "an empty drive waits for it");
        v.window.invoke_close_vice();
        assert!(!v.window.get_fetching() && v.window.get_status().is_empty());
        s.run(900);
        assert!(!v.window.get_playing() && v.window.get_status().is_empty() && !w.place().downloads().join("0/600").exists());
    })
}

#[test]
fn running_something_else_while_one_is_being_fetched_runs_only_that() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(150));
        let v = at_just_released(s, &w, &c);
        v.window.global::<Do>().invoke_run("600".into());
        v.window.global::<Do>().invoke_run(shown(&v)[0].as_str().into());
        assert!(v.window.get_playing());
        let says = v.window.get_status();
        s.run(900);
        assert!(v.window.get_playing() && v.window.get_status() == says);
        v.window.invoke_close_vice();
    })
}

#[test]
fn one_that_cannot_be_fetched_says_why() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        c.trouble.store(true, std::sync::atomic::Ordering::SeqCst);
        v.window.global::<Do>().invoke_run("600".into());
        s.until("why", || v.window.get_status().contains("it is down"));
        assert!(!v.window.get_playing() && !v.window.get_fetching());
    })
}

#[test]
fn a_starred_one_runs_from_the_library_once_an_update_has_brought_it() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        v.window.global::<Do>().invoke_star("600".into());
        super::touch(&w.at("lib/Games"), "New 600/Ozone/whole.d64");
        let e = crate::model::Entry { version: "5.1.3".into(), collection: "CSDB-games".into(), path: "New 600/Ozone".into(), id: Some(600), name: "New 600".into(), group: "Ozone".into(), year: 1989 };
        w.store().add(&crate::capture::Captured { version: "5.1.3".into(), collection: "CSDB-games".into(), seen: "2027-01-08".into(), entries: vec![e] }).unwrap();
        v.window.invoke_open(r#""Favourites""#.into());
        v.window.global::<Do>().invoke_run("600".into());
        s.until("it runs", || v.window.get_playing());
        assert_eq!(v.window.get_file_name(), "whole.d64");
        assert_eq!(asked(&c, "/entries/"), 0);
        v.window.invoke_close_vice();
    })
}

#[test]
fn clicking_again_while_it_is_being_fetched_does_not_start_over() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(100));
        let v = at_just_released(s, &w, &c);
        v.window.global::<Do>().invoke_run("600".into());
        s.until("the first file", || asked(&c, "/bin/") > 0);
        v.window.global::<Do>().invoke_run("600".into());
        s.until("it runs", || v.window.get_playing());
        s.run(300);
        assert_eq!((asked(&c, "/entries/"), asked(&c, "/bin/")), (1, 2));
        v.window.invoke_close_vice();
    })
}

#[test]
fn disk_order_is_kept_if_the_fetched_files_go_meanwhile() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = at_just_released(s, &w, &c);
        v.window.global::<Do>().invoke_run("600".into());
        s.until("it runs", || v.window.get_playing());
        v.window.invoke_fix_disks();
        v.window.invoke_close_vice();
        fs::remove_dir_all(w.place().downloads()).unwrap();
        v.window.invoke_save_disks(false);
        assert_eq!(w.store().get::<Vec<PathBuf>>("disks", "600"), Some(vec!["x side1.d64".into(), "x side2.d64".into()]));
    })
}

const MUSIC: i32 = 4;

/// Choosing a kind used to show nothing if the newest fifty had none of it.
#[test]
fn choosing_a_kind_looks_further_back_until_it_finds_some() {
    on_stage(|s| {
        let (w, c) = (World::new(), Csdb { fresh: 160, ..Default::default() });
        let v = at_just_released(s, &w, &c);
        v.window.invoke_set_fresh_kind(MUSIC);
        s.until("the music", || fresh_tiles(&v).len() == 5);
        s.run(300);
        assert_eq!(asked(&c, "/aql/"), 4);
    })
}

/// There is plenty of it already, so the server is left alone until there's a reason to ask.
#[test]
fn a_kind_that_fills_the_page_asks_for_more_only_when_told_to() {
    on_stage(|s| {
        let (w, c) = (World::new(), Csdb { fresh: 160, ..Default::default() });
        let v = at_just_released(s, &w, &c);
        v.window.invoke_set_fresh_kind(1);
        s.run(300);
        assert_eq!((fresh_tiles(&v).len(), asked(&c, "/aql/")), (25, 1));
        v.window.global::<Do>().invoke_show_more();
        s.until("more demos", || fresh_tiles(&v).len() >= 49);
        s.run(300);
        assert_eq!(asked(&c, "/aql/"), 2);
    })
}

/// It could ask for ever otherwise, and be blocked for it.
#[test]
fn looking_further_back_gives_up_if_the_server_fails_or_repeats_itself() {
    on_stage(|s| {
        for stuck in [false, true] {
            let (w, c) = (World::new(), Csdb { fresh: 160, stuck, ..Default::default() });
            let v = at_just_released(s, &w, &c);
            c.trouble.store(!stuck, std::sync::atomic::Ordering::SeqCst);
            v.window.invoke_set_fresh_kind(MUSIC);
            s.run(500);
            assert_eq!((asked(&c, "/aql/"), v.window.get_fresh_busy()), (2, false), "stuck: {stuck}");
        }
    })
}

#[test]
fn whatever_runs_goes_into_the_machine_it_was_made_for_and_comes_out_when_it_is_closed() {
    on_stage(|s| {
        let w = World::new();
        let all = [("10", "a.crt", "C64: Game aaa"), ("11", "a.tap", "C2N: Game bbb"), ("12", "a.prg", "1541: Game ccc"), ("13", "a.d64", "1541: Game ddd")];
        for (i, f, _) in all { let d = w.at(&format!("lib/Games/Game{i}/Grp")); fs::remove_dir_all(&d).unwrap(); super::touch(&d, f) }
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        for (i, _, says) in all {
            v.window.global::<Do>().invoke_run(i.into());
            s.run(50);
            assert_eq!((v.window.get_in_drive().as_str(), v.window.get_drive_shown()), (says, true));
            v.window.invoke_close_vice();
            s.run(50);
            assert_eq!((v.window.get_in_drive().as_str(), v.window.get_bar_open()), ("", true), "it is still coming out");
        }
        s.until("the bar goes away", || !v.window.get_bar_open());
    })
}

#[cfg(unix)]
#[test]
fn the_drive_has_the_disk_that_is_really_in() {
    on_stage(|s| {
        for refuses in ["none", "mount"] {
            let (w, m) = (World::new(), Pretend { refuses, ..Default::default() }.on());
            for_the_ultimate(&w, &m.address);
            let v = run_first(s, &w);
            s.run_unanswered(50);
            assert!(v.window.get_status().contains("looking for") && v.window.get_drive_shown(), "{}", v.window.get_status());
            s.until("the first side", || v.window.get_status().contains("aren't kept"));
            assert!(v.window.get_in_drive().ends_with(", Disk 1"), "{}", v.window.get_in_drive());
            v.window.invoke_play_file(1);
            assert!(v.window.get_in_drive().ends_with(", Disk 2"), "{}", v.window.get_in_drive());
            if refuses == "none" { s.run(300) } else { s.until("it says so", || v.window.get_status().contains("Couldn't change")) }
            assert!(v.window.get_in_drive().ends_with(if refuses == "none" { ", Disk 2" } else { ", Disk 1" }), "{}", v.window.get_in_drive());
            if refuses != "none" {
                // Both are asked for before either is refused.
                for i in [1, 0] { v.window.invoke_play_file(i) }
                s.run(400);
                assert!(v.window.get_in_drive().ends_with(", Disk 1") && v.window.get_file_index() == 0, "{}", v.window.get_in_drive());
            }
            v.window.invoke_close_vice();
            s.run(100);
        }
    })
}

#[cfg(unix)]
#[test]
fn a_disk_that_vice_did_not_take_is_not_shown_in_the_drive() {
    on_stage(|s| {
        let w = World::new();
        fs::write(w.at("vice/x64sc"), "#!/bin/sh\nexec sleep 30\n").unwrap();
        let v = run_first(s, &w);
        s.run(50);
        v.window.invoke_play_file(1);
        s.until("it says so", || v.window.get_status().contains("isn't answering"));
        assert!(v.window.get_in_drive().ends_with(", Disk 1") && v.window.get_file_index() == 0, "{}", v.window.get_in_drive());
        v.window.invoke_close_vice();
    })
}

/// The timer that ended the first slide used to end the next one too.
#[cfg(unix)]
#[test]
fn a_disk_swapped_soon_after_another_is_still_seen_going_in() {
    on_stage(|s| {
        let (w, m) = (World::new(), Pretend::default().on());
        for_the_ultimate(&w, &m.address);
        let v = run_first(s, &w);
        s.until("the first side", || v.window.get_status().contains("aren't kept"));
        s.run(700);
        v.window.invoke_play_file(1);
        s.run(400);
        // Nothing but a disk's label has this colour, and it is out of sight once the disk is in.
        let label = Rgb565Pixel::from(slint::Rgb8Pixel::new(0xe9, 0xe5, 0xd8)).0;
        let seen = || s.picture()[808 * 1200..].iter().filter(|p| **p == label).count();
        let (mut most, t) = (0, Instant::now());
        while t.elapsed() < Duration::from_millis(500) { most = most.max(seen()); s.run(20) }
        assert!(most > 1000, "{most}");
        assert!(seen() < 200, "it is in by now: {}", seen());
    })
}

#[test]
fn the_drive_makes_way_for_the_name_in_a_narrow_window() {
    on_stage(|s| {
        let w = World::new();
        let v = w.open(Csdb::default());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.global::<Do>().invoke_run("10".into());
        s.run(50);
        assert!(v.window.get_drive_shown());
        s.0.set_size(PhysicalSize::new(780, 860));
        s.run(100);
        let narrow = v.window.get_drive_shown();
        // With the buttons gone there would be room, but nothing should appear now.
        v.window.invoke_close_vice();
        s.run(50);
        let closing = v.window.get_drive_shown();
        s.0.set_size(PhysicalSize::new(1200, 860));
        assert_eq!((narrow, closing), (false, false));
    })
}

#[test]
fn a_chart_is_shown_in_order_and_runs_from_the_library_if_it_can() {
    on_stage(|s| {
        let (w, c) = (with_demos(), with_fresh(0));
        let v = w.open(c.clone());
        s.until("first disk", || !shown(&v).is_empty());
        s.run(300);
        assert_eq!(asked(&c, "/charts/"), 0);
        v.window.invoke_open_charts();
        let tiles = || v.window.get_chart_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).collect::<Vec<_>>();
        s.until("the chart", || tiles().len() == 2 && tiles()[1].group == "Fairlight");
        let says = |n: usize| (tiles()[n].place, tiles()[n].name.to_string(), tiles()[n].date.to_string());
        assert_eq!((says(0), says(1)), ((1, "Best".into(), "9.9".into()), (2, "Legacy".into(), "9.5 · 1990".into())));
        v.window.global::<Do>().invoke_run("901".into());
        assert!(v.window.get_playing() && !v.window.get_fetching());
        v.window.global::<Do>().invoke_run("700".into());
        s.until("the other, once it is here", || v.window.get_playing() && v.window.get_status().contains("Best"));
        assert_eq!(asked(&c, "/entries/"), 1);
        v.window.invoke_close_vice();
        // Each chart is asked for when it is opened, and not again that day.
        v.window.invoke_set_chart(1);
        s.until("another chart", || !v.window.get_chart_busy() && tiles().len() == 2);
        v.window.invoke_set_chart(0);
        v.window.invoke_open_charts();
        s.run(300);
        assert_eq!((asked(&c, "/charts/demos"), asked(&c, "/charts/onefiledemos"), asked(&c, "/charts/")), (1, 1, 2));
        v.window.invoke_set_chart(2);
        s.until("it says why not", || v.window.get_chart_summary().contains("it is down"));
        assert!(tiles().is_empty());
        // It isn't asked again just for going back there.
        v.window.invoke_set_chart(0);
        v.window.invoke_set_chart(2);
        s.run(300);
        assert!(v.window.get_chart_summary().contains("it is down"), "{}", v.window.get_chart_summary());
    })
}

#[test]
fn a_pick_from_the_charts_is_on_the_disk_and_can_be_run() {
    on_stage(|s| {
        let (w, c) = (World::new(), with_fresh(0));
        let v = w.open(c.clone());
        s.until("first disk", || !shown(&v).is_empty());
        drop(v);
        let mut d: Disc = w.store().get("disc", "5.1.2").unwrap();
        let old = crate::fresh::Item { id: 700, category: 1, name: "Best".into(), group: "".into(), date: None, added: "".into(), ai: false }.release();
        d.picks.push(crate::discs::Pick { key: old.key.clone(), reason: "No. 1 in CSDb's demo chart".into(), ..Default::default() });
        d.extra.push(old);
        w.store().put("disc", "5.1.2", &d).unwrap();
        let v = w.open(c);
        s.until("the disk", || shown(&v).last().is_some_and(|k| k == "700"));
        v.window.global::<Do>().invoke_run("700".into());
        s.until("it runs", || v.window.get_playing() && v.window.get_status().contains("Best"));
        v.window.invoke_close_vice();
    })
}

#[test]
fn one_from_the_charts_that_is_empty_in_the_library_is_fetched() {
    on_stage(|s| {
        let (w, c) = (with_demos(), with_fresh(0));
        fs::remove_file(w.at("lib/Demos/F/Fairlight/Legacy/a.d64")).unwrap();
        // It was seen on another page before.
        w.store().put("empty", "901", &true).unwrap();
        let v = w.open(c.clone());
        s.until("first disk", || !shown(&v).is_empty());
        v.window.invoke_open_charts();
        let tile = || v.window.get_chart_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.key == "901");
        s.until("it can be run", || tile().is_some_and(|t| !t.empty));
        v.window.global::<Do>().invoke_run("901".into());
        s.until("it runs", || v.window.get_playing() && v.window.get_status().contains("Legacy"));
        assert_eq!(asked(&c, "/entries/901/"), 1);
        v.window.invoke_close_vice();
    })
}
