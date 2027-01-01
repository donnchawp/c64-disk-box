use crate::vice::*;
use std::{io::{Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, thread, time::{Duration, Instant}};

fn args(setup: Setup, file: &str, flip: Option<&str>) -> Vec<String> { args_with(setup, file, flip, None) }
fn args_with(setup: Setup, file: &str, flip: Option<&str>, memory: Option<(&Path, u32)>) -> Vec<String> {
    arguments(&Start { setup: &setup, file: Path::new(file), port: 6510, standard: Path::new("/app/standard.ini"), flip_list: flip.map(Path::new), memory })
        .iter().map(|a| a.to_string_lossy().into_owned()).collect()
}
fn has(a: &[String], want: &[&str]) -> bool { a.windows(want.len()).any(|w| w == want) }

#[test]
fn standard_setup_ignores_saved_settings_and_saves_nothing() {
    let a = args(Setup::default(), "/x/demo.d64", None);
    assert!(has(&a, &["-config", "/app/standard.ini"]) && has(&a, &["+saveres"]) && has(&a, &["-autostart", "/x/demo.d64"]), "{a:?}");
}

#[test]
fn my_vice_uses_saved_settings_and_saves_nothing() {
    let a = args(Setup { own: true, ..Default::default() }, "/x/demo.d64", None);
    assert!(!a.contains(&"-config".to_string()) && has(&a, &["+saveres"]), "{a:?}");
}

#[test]
fn chosen_config_and_cartridge_are_used() {
    let a = args(Setup { config: Some("/my/ar.ini".into()), cartridge: Some("/my/ar6.crt".into()), ..Default::default() }, "/x/demo.d64", None);
    assert!(has(&a, &["-config", "/my/ar.ini"]) && has(&a, &["-cartcrt", "/my/ar6.crt"]), "{a:?}");
}

#[test]
fn a_game_on_cartridge_replaces_the_setups_cartridge() {
    let a = args(Setup { cartridge: Some("/my/ar6.crt".into()), ..Default::default() }, "/x/game.CRT", None);
    assert!(has(&a, &["-cartcrt", "/x/game.CRT"]) && !a.contains(&"/my/ar6.crt".to_string()) && !a.contains(&"-autostart".to_string()), "{a:?}");
}

#[test]
fn tunes_play_in_vsid_without_c64_options() {
    let a = args(Setup { cartridge: Some("/my/ar6.crt".into()), ..Default::default() }, "/x/tune.SID", None);
    assert_eq!((program(Path::new("/x/tune.SID")), program(Path::new("/x/a.prg"))), ("vsid", "x64sc"));
    assert_eq!(a, ["+saveres", "/x/tune.SID"]);
}

#[test]
fn every_side_is_in_the_flip_list() {
    let sides = [PathBuf::from("/x/a 1.d64"), "/x/a 2.d64".into()];
    assert_eq!(flip_list(&sides), "# Vice fliplist file\n\nUNIT 8\n/x/a 1.d64\n/x/a 2.d64\n");
    assert!(has(&args(Setup::default(), "/x/a 1.d64", Some("/t/f.vfl")), &["-flipname", "/t/f.vfl"]));
}

/// Reads one command, as VICE does.
fn line(s: &mut TcpStream) -> String {
    let (mut got, mut b) = (vec![], [0]);
    while !got.ends_with(b"\n") && s.read(&mut b).unwrap_or(0) > 0 { got.push(b[0]) }
    String::from_utf8(got).unwrap()
}
/// A monitor that the app has just reached. The other end is VICE's, with the greeting over and the port closed as asked.
fn reached(cartridge: bool) -> (Monitor, TcpStream) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let m = Monitor::new(l.local_addr().unwrap().port(), cartridge);
    let h = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        assert_eq!(line(&mut s), "resourceset \"MonitorServer\" \"0\"\n");
        drop(l);
        s.write_all(b"(C:$fd75) (C:$fd75) ").unwrap();
        assert_eq!(line(&mut s), "x\n");
        s
    });
    m.connect();
    (m, h.join().unwrap())
}
/// Answers like VICE's monitor until it is told to carry on, and returns everything it was sent.
fn fake_monitor(screen: &'static str) -> (Monitor, thread::JoinHandle<String>) { fake(screen, false) }
fn fake(screen: &'static str, cartridge: bool) -> (Monitor, thread::JoinHandle<String>) {
    let (m, mut s) = reached(cartridge);
    (m, thread::spawn(move || {
        let mut got = String::new();
        while !got.ends_with("x\n") {
            let l = line(&mut s);
            if l.is_empty() { break }
            if l == "sc\n" { s.write_all(screen.as_bytes()).unwrap() }
            if l != "x\n" { s.write_all(b"(C:$e5cf) ").unwrap() }
            got += &l;
        }
        got
    }))
}

#[test]
fn inserting_a_disk_tells_vice_and_carries_on() {
    let (m, h) = fake_monitor("");
    m.insert(Path::new("/x/Älva (B) [Lethargy].d64")).unwrap();
    assert_eq!(h.join().unwrap(), "attach \"/x/Älva (B) [Lethargy].d64\" 8\nx\n");
}

#[test]
fn file_name_with_a_quote_is_refused_clearly() {
    let e = Monitor::new(1, false).insert(Path::new("/x/7\" single.d64")).unwrap_err();
    assert!(e.to_string().contains("quotation mark"), "{e}");
}

#[test]
fn run_is_typed_only_after_the_program_loads() {
    // Real screens from VICE 3.9 with an Action Replay 6.
    let waiting = "*C:04c8       fastload v6.0  (c) datel 1989\n*C:0518  ready.\n*C:0540  load\"*\",8,1\n*C:0590  searching for *\n*C:05b8  loading $0801 $24ad\n";
    let done = "*C:0518  ready.\n*C:0540  load\"*\",8,1\n*C:0590  searching for *\n*C:05b8  loading $0801 $24ad\n*C:05e0  ready.\n";
    for (screen, want) in [(waiting, false), (done, true), ("*C:04c8  ready.\n", false)] {
        let (m, h) = fake_monitor(screen);
        assert_eq!(m.loaded().unwrap(), want, "{screen}");
        assert_eq!(h.join().unwrap(), "sc\nx\n");
    }
    let (m, h) = fake_monitor("");
    m.type_run().unwrap();
    assert_eq!(h.join().unwrap(), "keybuf run\\x0d\nx\n");
}

#[test]
fn vice_not_answering_is_an_error() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(Monitor::new(port, false).loaded().is_err());
}

#[test]
fn a_releases_own_setup_beats_the_one_for_its_kind() {
    use crate::{model::Kind, store::Store};
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    let name = |kind| setup_for(&s, "42", kind, Path::new("a.d64")).name;
    assert_eq!(name(Kind::Demo), "Standard C64");
    add_setup(&s, &Setup { name: "Action Replay".into(), cartridge: Some("/ar.crt".into()), ..Default::default() }).unwrap();
    choose_for_kind(&s, Kind::Demo, "My VICE").unwrap();
    assert_eq!((name(Kind::Demo), name(Kind::Game)), ("My VICE".into(), "Standard C64".into()));
    choose_for_release(&s, "42", "Action Replay").unwrap();
    assert_eq!(setup_for(&s, "42", Kind::Demo, Path::new("a.d64")).cartridge, Some("/ar.crt".into()));
    // A setup that has been removed falls back instead of failing.
    remove_setup(&s, "Action Replay").unwrap();
    assert_eq!(name(Kind::Demo), "My VICE");
    // The two that always exist can't be replaced.
    assert!(add_setup(&s, &Setup { name: "My VICE".into(), ..Default::default() }).is_err());
}

#[test]
fn a_copyright_sign_on_screen_is_not_the_end_of_the_reply() {
    // VICE sends a screen in pieces, and an Action Replay's says "(c) datel".
    let (m, mut s) = reached(false);
    let h = thread::spawn(move || {
        let mut b = [0; 64];
        s.read_exact(&mut b[..3]).unwrap();
        s.write_all(b"(C:$0216) Displaying 40x25\n*C:04c8  fastload v6.0  (c) ").unwrap();
        thread::sleep(std::time::Duration::from_millis(80));
        s.write_all(b"datel 1989\n*C:05b8  loading $0801 $24ad\n*C:05e0  ready.\n(C:$0216) ").unwrap();
        s.read_exact(&mut b[..2]).unwrap();
    });
    assert!(m.loaded().unwrap());
    h.join().unwrap();
}

#[test]
fn a_prompt_before_the_reply_does_not_hide_it() {
    let (m, mut s) = reached(false);
    let h = thread::spawn(move || {
        let mut b = [0; 64];
        s.write_all(b"(C:$0216) ").unwrap();
        s.read_exact(&mut b[..3]).unwrap();
        thread::sleep(std::time::Duration::from_millis(60));
        s.write_all(b"*C:05b8  loading $0801 $24ad\n*C:05e0  ready.\n(C:$0216) ").unwrap();
        while s.read(&mut b).unwrap_or(0) > 0 {}
    });
    assert!(m.loaded().unwrap());
    drop(m);
    h.join().unwrap();
}

#[test]
fn the_config_comes_first_because_vice_ignores_it_anywhere_else() {
    for setup in [Setup::default(), Setup { config: Some("/my/ar.ini".into()), ..Default::default() }] {
        assert_eq!(args(setup, "/x/demo.d64", None)[0], "-config");
    }
}

#[cfg(unix)]
#[test]
fn stopping_vice_stops_everything_it_started() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let (bin, note) = (d.path().join("x64sc"), d.path().join("child"));
    // Like VICE's launcher, but with a child that ignores polite requests. The Mac's bash is too old for BASHPID.
    std::fs::write(&bin, format!("#!/bin/bash\n(trap '' TERM; echo ${{BASHPID:-$(sh -c 'echo $PPID')}} > '{}'; while true; do sleep 0.1; done) &\nwait\n", note.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let v = Vice::start(d.path(), &Setup::default(), Path::new("/x/a.d64"), &[], None, &d.path().join("t")).unwrap();
    let pid = loop { if let Some(p) = std::fs::read_to_string(&note).ok().filter(|p| p.ends_with('\n')) { break p.trim().to_string() } thread::sleep(std::time::Duration::from_millis(10)) };
    let alive = || std::process::Command::new("kill").args(["-0", &pid]).stderr(std::process::Stdio::null()).status().unwrap().success();
    assert!(alive());
    drop(v);
    thread::sleep(std::time::Duration::from_millis(100));
    assert!(!alive());
}

#[cfg(unix)]
#[test]
fn the_disk_is_ejected_before_vice_is_stopped() {
    // VICE finishes writing a save only when the disk is ejected.
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let bin = d.path().join("x64sc");
    std::fs::write(&bin, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut v = Vice::start(d.path(), &Setup::default(), Path::new("/x/a.d64"), &[], None, &d.path().join("t")).unwrap();
    let (m, h) = fake_monitor("");
    v.monitor = m;
    drop(v);
    assert_eq!(h.join().unwrap(), "detach 8\nx\n");
}

/// VICE keeps what a game saved on its cartridge only once the cartridge comes out. It counts in hexadecimal, so 20 is the cartridge port.
#[test]
fn a_cartridge_comes_out_too_so_that_its_saves_are_kept() {
    let (m, h) = fake("", true);
    m.eject().unwrap();
    assert_eq!(h.join().unwrap(), "detach 8\ndetach 20\nx\n");
}

/// Something else has VICE's monitor: we can connect, but get no answer.
#[test]
fn a_vice_that_answers_someone_else_is_noticed() {
    for hangs_up in [false, true] {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let m = Monitor::new(l.local_addr().unwrap().port(), false).patient_for(Duration::from_millis(200));
        let h = thread::spawn(move || { let (s, _) = l.accept().unwrap(); if !hangs_up { thread::sleep(Duration::from_millis(600)) } drop((s, l)) });
        m.connect();
        assert!(m.taken() && m.insert(Path::new("/x/a.d64")).is_err(), "hangs up: {hangs_up}");
        h.join().unwrap();
    }
}

/// VICE asks us what to do when a program crashes or its monitor is opened, and stands still until it hears.
#[test]
fn vice_is_never_left_waiting_for_an_answer() {
    let (_m, mut s) = reached(false);
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    for _ in 0..2 {
        s.write_all(b"An error occurred: Main CPU: JAM at $080D\n(C:$080d) ").unwrap();
        assert_eq!(line(&mut s), "x\n");
        // It isn't told again and again.
        s.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        assert_eq!(line(&mut s), "");
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    }
}

#[test]
fn a_vice_that_starts_late_is_still_reached() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let m = Monitor::new(port, false);
    let h = thread::spawn({ let m = m.clone(); move || m.connect() });
    thread::sleep(Duration::from_millis(300));
    let l = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let asked = Instant::now();
    let (mut s, _) = l.accept().unwrap();
    // The sooner the better: until then, anything else could get there first.
    assert!(asked.elapsed() < Duration::from_millis(200), "{:?}", asked.elapsed());
    line(&mut s);
    s.write_all(b"(C:$fd75) ").unwrap();
    h.join().unwrap();
    assert!(!m.taken());
}

#[test]
fn a_tape_has_its_own_setup_whatever_kind_of_release_it_is_in() {
    use crate::{model::Kind, store::Store};
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    let name = |file: &str| setup_for(&s, "42", Kind::Game, Path::new(file)).name;
    // Someone's own VICE may have a fast disk ROM, which can't load tapes.
    choose_for_kind(&s, Kind::Game, "My VICE").unwrap();
    assert_eq!([name("a.T64"), name("a.tap"), name("a.d64")], ["Standard C64", "Standard C64", "My VICE"]);
    add_setup(&s, &Setup { name: "Datasette".into(), ..Default::default() }).unwrap();
    choose_for_tapes(&s, "Datasette").unwrap();
    assert_eq!([name("a.t64"), name("a.d64")], ["Datasette", "My VICE"]);
    choose_for_release(&s, "42", "My VICE").unwrap();
    assert_eq!(name("a.t64"), "My VICE");
}

#[test]
fn a_memory_image_is_given_to_the_program_that_needs_it() {
    let ar = || Setup { cartridge: Some("/my/ar6.crt".into()), ..Default::default() };
    let memory = Some((Path::new("/x/film.reu"), 16384));
    // It uses the cartridge port, so the setup's cartridge stays out. The library's file must never be written to.
    let a = args_with(ar(), "/x/player.prg", None, memory);
    assert!(has(&a, &["-reu"]) && has(&a, &["-reusize", "16384", "+reuimagerw", "-reuimage", "/x/film.reu"]), "{a:?}");
    assert!(!a.contains(&"-cartcrt".to_string()), "{a:?}");
    // A game on cartridge has that port, and a tune has no use for it.
    for file in ["/x/game.crt", "/x/a.sid"] { assert!(!args_with(ar(), file, None, memory).contains(&"-reu".to_string()), "{file}") }
}

#[test]
fn a_memory_image_of_an_odd_size_is_made_up_to_one_vice_accepts() {
    let d = tempfile::tempdir().unwrap();
    let (image, work) = (d.path().join("a.reu"), d.path().join("work"));
    std::fs::write(&image, vec![7; 1920 * 1024]).unwrap();
    let (copy, size) = fit_memory(&image, &work).unwrap();
    let made = std::fs::read(&copy).unwrap();
    assert_eq!((size, made.len(), made[1920 * 1024 - 1], made[1920 * 1024]), (2048, 2048 * 1024, 7, 0));
    assert_eq!(std::fs::metadata(&image).unwrap().len(), 1920 * 1024);
    // One that fits is used where it is.
    std::fs::write(&image, vec![7; 512 * 1024]).unwrap();
    assert_eq!(fit_memory(&image, &work).unwrap(), (image, 512));
}

#[test]
fn a_show_starts_programs_by_itself_whatever_the_setup() {
    let s = Setup { config: Some("/my/ar.ini".into()), cartridge: Some("/my/ar6.crt".into()), ..Default::default() };
    let a: Vec<String> = show_arguments(&Start { setup: &s, file: Path::new("/x/1.prg"), port: 6510, standard: Path::new("/app/standard.ini"), flip_list: None, memory: None }).iter().map(|a| a.to_string_lossy().into_owned()).collect();
    assert!(has(&a, &["-config", "/my/ar.ini"]) && has(&a, &["-autostartprgmode", "1"]) && has(&a, &["+cart"]) && has(&a, &["-jamaction", "1"]) && !has(&a, &["-cartcrt"]), "{a:?}");
}

#[test]
fn a_vice_that_says_nothing_has_not_started_the_next_program() {
    let (m, _s) = reached(false);
    assert!(m.change_to(Path::new("/x/2.prg")).is_err());
}

/// A VICE that says these about its contrast, one after another. Once it changes programs, the old one makes a last sound, and the new one its first after 400 ms. Returns what it was sent.
fn with_contrast(says: &'static [&'static str]) -> (Monitor, thread::JoinHandle<String>) {
    let (m, mut s) = reached(false);
    (m, thread::spawn(move || {
        let (mut got, mut says) = (String::new(), says.iter());
        let (mut watches, mut starting) = (false, false);
        loop {
            let l = line(&mut s);
            if l.is_empty() { return got }
            got += &l;
            if l == "x\n" {
                if !std::mem::take(&mut starting) || !watches { continue }
                for wait in [0, 400] {
                    thread::sleep(Duration::from_millis(wait));
                    if s.write_all(b"#1 (Stop on store d418)  255/$0ff\n.C:1003  8D 18 D4  STA $D418\n(C:$1006) ").is_err() { return got }
                    if wait == 0 { got += &line(&mut s) }
                }
                continue
            }
            if l.starts_with("resourceget") { s.write_all(says.next().unwrap().as_bytes()).unwrap() }
            watches = l.starts_with("watch") || watches && l != "delete\n";
            starting |= l.starts_with("autostart");
            // The prompt doesn't come after this one until VICE carries on.
            let _ = s.write_all(if l.starts_with("autostart") { b"autostarting /x/2.prg #0\n" } else { b"(C:$e5cf) " });
        }
    }))
}

/// VICE's sound dips every time it is stopped, and pops if its volume is changed. Until the program makes a sound there is nothing to hear.
#[test]
fn the_picture_is_dark_until_the_next_program_makes_a_sound() {
    let (m, h) = with_contrast(&["VICIIColorContrast=1100\n"]);
    let asked = Instant::now();
    m.change_to(Path::new("/x/2.prg")).unwrap();
    assert!((400..1500).contains(&asked.elapsed().as_millis()), "{:?}", asked.elapsed());
    drop(m);
    let sent = h.join().unwrap();
    let stops: Vec<&str> = sent.split_terminator("x\n").collect();
    let [start, old, new, light] = stops[..] else { panic!("{sent}") };
    assert!(start.contains("Contrast\" \"0\"") && start.contains("watch store d418") && start.ends_with("autostart \"/x/2.prg\"\n"), "{sent}");
    assert_eq!((old, new, light), ("", "delete\n", "resourceset \"VICIIColorContrast\" \"1100\"\n"));
}

#[test]
fn a_vice_that_cannot_go_dark_still_changes_programs() {
    let (m, h) = with_contrast(&["Unknown resource.\n"]);
    m.change_to(Path::new("/x/2.prg")).unwrap();
    drop(m);
    assert!(h.join().unwrap().ends_with("\"\nautostart \"/x/2.prg\"\nx\n"));
}

/// If its answer was missed it is asked again, and by then it is dark already.
#[test]
fn a_picture_that_is_already_dark_does_not_stay_so() {
    let (m, h) = with_contrast(&["VICIIColorContrast=0\n", "VICIIColorContrast=1100\n", "VICIIColorContrast=0\n"]);
    for _ in 0..3 { m.change_to(Path::new("/x/2.prg")).unwrap() }
    drop(m);
    let sent = h.join().unwrap();
    let lit: Vec<&str> = sent.lines().filter(|l| l.contains("resourceset") && !l.ends_with("\"0\"")).filter_map(|l| l.split('"').nth(3)).collect();
    assert_eq!(lit, ["1250", "1100", "1100"]);
}

#[test]
fn stop_does_not_wait_for_a_program_to_start() {
    let (m, s) = reached(false);
    let changing = thread::spawn({ let m = m.clone(); move || m.change_to(Path::new("/x/2.prg")) });
    let h = thread::spawn(move || {
        let mut s = s;
        let mut next = || Some(line(&mut s)).filter(|l| !l.is_empty()).map(|l| if l != "x\n" { let _ = s.write_all(b"VICIIColorContrast=1100\n(C:$e5cf) "); });
        while next().is_some() {}
    });
    thread::sleep(Duration::from_millis(500));
    assert!(!changing.is_finished());
    let asked = Instant::now();
    m.give_up();
    changing.join().unwrap().unwrap();
    assert!(asked.elapsed() < Duration::from_millis(300), "{:?}", asked.elapsed());
    drop(m);
    h.join().unwrap();
}

fn put_vice(dir: &Path) { std::fs::create_dir_all(dir).unwrap(); std::fs::write(dir.join(format!("x64sc{}", std::env::consts::EXE_SUFFIX)), "").unwrap() }

/// On Windows, Assembly64 is told where the program itself is. On a Mac, it's an app beside the folder of programs.
#[test]
fn finds_the_vice_that_assembly64_uses() {
    for program in ["VICE/bin/x64sc.exe", "VICE/x64sc.app"] {
        let d = tempfile::tempdir().unwrap();
        put_vice(&d.path().join("VICE/bin"));
        std::fs::create_dir_all(d.path().join(".assembly64/db")).unwrap();
        std::fs::write(d.path().join(".assembly64/db/emulators.json"), serde_json::json!([{ "path": d.path().join(program) }]).to_string()).unwrap();
        assert_eq!(crate::vice::find(d.path()), Some(d.path().join("VICE/bin")), "{program}");
    }
}

#[test]
fn vice_can_be_chosen_by_its_own_folder_or_the_one_with_the_programs() {
    let d = tempfile::tempdir().unwrap();
    put_vice(&d.path().join("VICE/bin"));
    for chosen in ["VICE", "VICE/bin"] { assert_eq!(crate::vice::folder_in(&d.path().join(chosen)), Some(d.path().join("VICE/bin"))) }
    assert_eq!(crate::vice::folder_in(d.path()), None);
}

#[cfg(unix)]
#[test]
fn what_is_saved_in_vice_with_the_default_settings_is_there_the_next_time() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let (bin, used) = (d.path().join("x64sc"), d.path().join("used"));
    // Notes the settings it was given, then saves its own over them, as VICE does when asked to.
    std::fs::write(&bin, format!("#!/bin/sh\ncat \"$2\" > '{0}.new'\nprintf '[Version]\\nConfigVersion=3.10\\n' > \"$2\"\nmv '{0}.new' '{0}'\nexec sleep 30\n", used.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run = || {
        let _ = std::fs::remove_file(&used);
        let _v = Vice::start(d.path(), &Setup::default(), Path::new("/x/a.t64"), &[], None, &d.path().join("t")).unwrap();
        let since = Instant::now();
        while !used.exists() { assert!(since.elapsed() < Duration::from_secs(20), "VICE didn't start"); thread::sleep(Duration::from_millis(10)) }
        std::fs::read_to_string(&used).unwrap()
    };
    assert_eq!(run(), STANDARD);
    assert_eq!(run(), "[Version]\nConfigVersion=3.10\n");
}

#[test]
fn a_memory_expansion_saved_with_the_default_settings_is_only_for_the_run_that_needs_it() {
    let with = |setup: Setup, memory| args_with(setup, "/x/a.prg", None, memory);
    assert!(has(&with(Setup::default(), None), &["+reu"]));
    assert!(!has(&with(Setup::default(), Some((Path::new("/x/a.reu"), 512))), &["+reu"]));
    // Someone's own settings may have one on purpose.
    for s in [Setup { config: Some("/my/config".into()), ..Default::default() }, Setup { own: true, ..Default::default() }] { assert!(!has(&with(s, None), &["+reu"])) }
}

fn with_an_ultimate() -> (tempfile::TempDir, crate::store::Store) {
    let d = tempfile::tempdir().unwrap();
    let s = crate::store::Store::open(&d.path().join("t.db")).unwrap();
    crate::ultimate::save(&s, Some(&super::ultimate::nobody())).unwrap();
    (d, s)
}

#[test]
fn the_ultimate_is_a_choice_only_while_it_has_an_address() {
    use crate::model::Kind;
    let (_d, s) = with_an_ultimate();
    let demo = || setup_for(&s, "42", Kind::Demo, Path::new("a.d64"));
    choose_for_kind(&s, Kind::Demo, "Ultimate 64").unwrap();
    assert!(demo().ultimate);
    crate::ultimate::save(&s, None).unwrap();
    assert_eq!((demo().name.as_str(), demo().ultimate), ("Standard C64", false));
    // Its name is kept for it, or adding an address later would hide the user's setup.
    assert!(add_setup(&s, &Setup { name: "ultimate 64".into(), ..Default::default() }).is_err());
}

#[test]
fn vice_uses_the_setup_for_the_kind_when_the_ultimate_cannot() {
    use crate::model::Kind;
    let (_d, s) = with_an_ultimate();
    let name = |file| instead(&s, Kind::Demo, Path::new(file)).name;
    choose_for_release(&s, "42", "Ultimate 64").unwrap();
    choose_for_kind(&s, Kind::Demo, "My VICE").unwrap();
    assert_eq!([name("a.d64"), name("a.tap")], ["My VICE", "Standard C64"]);
    choose_for_kind(&s, Kind::Demo, "Ultimate 64").unwrap();
    assert_eq!(name("a.d64"), "Standard C64");
}

#[test]
fn setups_from_an_older_version_still_load() {
    let (_d, s) = with_an_ultimate();
    s.put("setup", "Action Replay", &serde_json::json!({"name": "Action Replay", "config": null, "cartridge": "/ar.crt", "own": false})).unwrap();
    assert!(setups(&s).iter().any(|x| x.name == "Action Replay" && x.cartridge.is_some()));
}

#[test]
fn the_setup_chosen_to_replace_the_ultimate_is_used() {
    use crate::model::Kind;
    let (_d, s) = with_an_ultimate();
    let name = |kind, file| instead(&s, kind, Path::new(file)).name;
    for k in [Kind::Demo, Kind::Game] { choose_for_kind(&s, k, "Ultimate 64").unwrap() }
    choose_for_tapes(&s, "Ultimate 64").unwrap();
    add_setup(&s, &Setup { name: "Action Replay".into(), ..Default::default() }).unwrap();
    choose_instead(&s, "Action Replay").unwrap();
    assert_eq!(name(Kind::Demo, "a.d64"), "Action Replay");
    // It may have a fast disk ROM, which can't load tapes.
    assert_eq!(name(Kind::Demo, "a.tap"), "Standard C64");
    // A kind that has a VICE setup keeps to it.
    choose_for_kind(&s, Kind::Game, "My VICE").unwrap();
    assert_eq!(name(Kind::Game, "a.d64"), "My VICE");
    // So does one that nothing was chosen for.
    assert_eq!(name(Kind::Intro, "a.prg"), "Standard C64");
    remove_setup(&s, "Action Replay").unwrap();
    assert_eq!(name(Kind::Demo, "a.d64"), "Standard C64");
}
