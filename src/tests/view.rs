//! Drives the real window code without a screen.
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
struct Stage(Rc<MinimalSoftwareWindow>);
impl Stage {
    /// Runs the window until something is true.
    fn until(&self, what: &str, ok: impl Fn() -> bool) {
        let started = Instant::now();
        while !ok() { assert!(started.elapsed() < Duration::from_secs(12), "never happened: {what}"); self.run(20) }
    }
    fn run(&self, ms: u64) {
        let (t, mut b) = (Instant::now(), vec![Rgb565Pixel(0); 1200 * 860]);
        while t.elapsed() < Duration::from_millis(ms) {
            while let Some(j) = { let j = JOBS.lock().unwrap().pop_front(); j } { j() }
            slint::platform::update_timers_and_animations();
            self.0.draw_if_needed(|r| { r.render(&mut b, 1200); });
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}
/// Slint allows one window thread per program, so tests take turns on it.
fn on_stage(scene: impl FnOnce(&Stage) + Send + 'static) {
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
struct Csdb { asked: Arc<Mutex<Vec<String>>>, slow: u64, no_picture: bool }
impl Fetch for Csdb {
    fn get(&self, url: &str, _: &str) -> Result<Vec<u8>> {
        self.asked.lock().unwrap().push(url.into());
        std::thread::sleep(Duration::from_millis(self.slow));
        if url.contains("/gfx/") { let mut b = std::io::Cursor::new(vec![]); image::DynamicImage::new_rgb8(8, 8).write_to(&mut b, image::ImageFormat::Png)?; return Ok(b.into_inner()) }
        let id = url.split("id=").nth(1).unwrap().split('&').next().unwrap();
        if self.no_picture { return Ok(format!("<CSDbData><Release><ID>{id}</ID><ReleaseYear>{}</ReleaseYear></Release></CSDbData>", year()).into()) }
        Ok(format!("<CSDbData><Release><ID>{id}</ID><ReleaseYear>{}</ReleaseYear><ScreenShot>https://csdb.dk/gfx/releases/0/{id}.png</ScreenShot></Release></CSDbData>", year()).into())
    }
}
fn year() -> String { crate::capture::day(SystemTime::now())[..4].into() }

/// Assembly64 with thirty games, each with three disk images.
struct World(tempfile::TempDir);
impl World {
    fn new() -> World {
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
    fn at(&self, p: &str) -> PathBuf { self.0.path().join(p) }
    fn place(&self) -> Place { crate::place::find(&self.at("home")).unwrap() }
    fn store(&self) -> Store { Store::open(&self.place().db()).unwrap() }
    fn open(&self, c: Csdb) -> Rc<View> {
        let v = view::open(&self.at("home"), self.place(), c, Duration::ZERO).unwrap();
        v.window.show().unwrap();
        v
    }
    fn stored(&self) -> Vec<String> { self.store().get::<Disc>("disc", "5.1.2").map(|d| d.picks.into_iter().map(|p| p.key).collect()).unwrap_or_default() }
}
fn shown(v: &View) -> Vec<String> { v.window.get_picks().iter().map(|t| t.key.to_string()).collect() }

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
        s.run(400);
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
fn typed(v: &View, text: &str) { v.window.set_shelf_search(text.into()); v.window.invoke_search_shelf(text.into()) }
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
        s.until("the group's releases", || v.window.get_group_lines().iter().map(|l| l.tile.name.to_string()).collect::<Vec<_>>() == ["Leaving Teramis", "Legacy"]);
        assert_eq!(v.window.get_page(), Page::Group);
        v.window.invoke_back();
        assert_eq!((v.window.get_page(), found(&v).len()), (Page::Found, 4));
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
        let w = with_demos();
        set_contact(&w.store(), "me@example.org").unwrap();
        // Keeps these demos off the first disk, which would look them up.
        w.store().put("disc", "5.0.0", &Disc::default()).unwrap();
        let c = Csdb::default();
        let v = w.open(c.clone());
        s.until("first disk", || !w.stored().is_empty());
        typed(&v, "leaving");
        s.until("results", || found(&v).contains(&"Leaving Teramis".into()));
        s.run(300);
        typed(&v, "legacy");
        s.until("a picture", || v.window.get_found_lines().iter().any(|l| l.tile.name == "Legacy" && l.tile.has_image));
        assert!(!c.asked.lock().unwrap().iter().any(|u| u.contains("id=902")));
    })
}
