//! A pretend Ultimate 64, made from what the firmware's source does and what a real one was seen to do.
use crate::ultimate::*;
use std::{io::{BufRead, BufReader, Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}, Arc, Mutex}, thread, time::Duration};

type Said = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
#[derive(Clone)]
pub struct Pretend { pub password: &'static str, pub drive: &'static str, /** Answers commands with this starting like so with an error. */ pub refuses: &'static str, /** How long it thinks before each answer. */ pub slow: u64, /** Goes quiet once it has been sent something to run. */ pub dies: bool, /** Switched off for now. */ pub off: Arc<AtomicBool>, /** How often it still has something to write to the disk that is in. */ pub writing: Arc<AtomicUsize> }
impl Default for Pretend { fn default() -> Self { Pretend { password: "", drive: r#"{"enabled":true,"bus_id":8,"type":"1541"}"#, refuses: "none", slow: 0, dies: false, off: Arc::default(), writing: Arc::default() } } }
pub struct Machine { pub address: Address, said: Said }
impl Pretend {
    pub fn on(self) -> Machine {
        let (web, dma) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let address = Address { host: "127.0.0.1".into(), password: self.password.into(), web: web.local_addr().unwrap().port(), dma: dma.local_addr().unwrap().port() };
        let said = Said::default();
        let (me, notes) = (self.clone(), said.clone());
        thread::spawn(move || for s in web.incoming().flatten() { let (me, notes) = (me.clone(), notes.clone()); thread::spawn(move || me.web(s, &notes)); });
        let notes = said.clone();
        thread::spawn(move || for s in dma.incoming().flatten() { self.dma(s, &notes) });
        Machine { address, said }
    }
    fn web(&self, s: TcpStream, said: &Said) {
        let (mut r, mut s) = (BufReader::new(s.try_clone().unwrap()), s);
        loop {
            let (mut first, mut length, mut password) = (String::new(), 0, String::new());
            if r.read_line(&mut first).unwrap_or(0) == 0 { return }
            loop {
                let mut l = String::new();
                if r.read_line(&mut l).unwrap_or(0) < 3 { break }
                let Some((name, value)) = l.trim().split_once(": ") else { continue };
                match name.to_lowercase().as_str() { "content-length" => length = value.parse().unwrap(), "x-password" => password = value.into(), _ => {} }
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).unwrap();
            if self.off.load(SeqCst) { return }
            thread::sleep(Duration::from_millis(self.slow));
            let what = first.trim().trim_end_matches(" HTTP/1.1").replace("/v1/", "");
            let writes = what.contains(":mount") && self.writing.load(SeqCst) > 0 && self.writing.fetch_sub(1, SeqCst) > 0;
            let status = if password != self.password || writes { "403 Forbidden" } else if what.contains("%3A") { "404 Not Found" } else if what.contains(self.refuses) { "415 Unsupported Media Type" } else { "200 OK" };
            // Real ones may list an error when all is well.
            let answer = format!(r#"{{"drives":[{{"a":{}}}],"C64 and Cartridge Settings":{{"RAM Expansion Unit":"Disabled","REU Size":"2 MB","Kernal ROM":"mine.bin"}},"errors":["OK"]}}"#, self.drive);
            if self.dies && what.contains("run_") { return }
            if status == "200 OK" { said.lock().unwrap().push((what, file_in(&body))) }
            if write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{answer}", answer.len()).is_err() { return }
        }
    }
    fn dma(&self, mut s: TcpStream, said: &Said) {
        let mut trusted = self.password.is_empty();
        let mut b = [0; 2];
        while s.read_exact(&mut b).is_ok() {
            let command = u16::from_le_bytes(b);
            let mut length = [0; 4];
            if s.read_exact(&mut length[..if command == 0xff0b { 3 } else { 2 }]).is_err() { return }
            let mut data = vec![0; u32::from_le_bytes(length) as usize];
            if s.read_exact(&mut data).is_err() { return }
            match command {
                0xff1f => { trusted = data == self.password.as_bytes(); s.write_all(&[trusted as u8]).unwrap() }
                _ if !trusted => return,
                0xff0e if self.dies => return,
                0xff0e => s.write_all(b"\x03U64").unwrap(),
                0xff07 => {
                    let (at, mut said) = (u32::from_le_bytes([data[0], data[1], data[2], 0]) as usize, said.lock().unwrap());
                    if at == 0 { said.push(("fill memory".into(), vec![])) }
                    let memory = &mut said.last_mut().unwrap().1;
                    assert_eq!(memory.len(), at);
                    memory.extend(&data[3..])
                }
                0xff0b => said.lock().unwrap().push(("run disk".into(), data)),
                _ => {}
            }
        }
    }
}
/// What was uploaded, without the wrapping.
fn file_in(body: &[u8]) -> Vec<u8> {
    let find = |what: &[u8], from: usize| body[from..].windows(what.len()).position(|w| w == what).map(|p| p + from);
    let Some(start) = find(b"\r\n\r\n", 0) else { return body.to_vec() };
    body[start + 4..find(b"\r\n--", start + 4).unwrap()].to_vec()
}
impl Machine {
    /// What it was told to do, without the questions.
    pub fn did(&self) -> Vec<(String, Vec<u8>)> { self.said.lock().unwrap().iter().filter(|s| !s.0.starts_with("GET")).cloned().collect() }
    pub fn told(&self) -> Vec<String> { self.did().into_iter().map(|d| d.0).collect() }
}
/// Nothing is there.
pub fn nobody() -> Address {
    let gone = || TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    Address { host: "127.0.0.1".into(), password: String::new(), web: gone(), dma: gone() }
}
fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf { let f = dir.join(name); std::fs::write(&f, bytes).unwrap(); f }

#[test]
fn each_kind_of_file_is_sent_whole_to_what_runs_it() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
    let u = Ultimate::new(m.address.clone());
    // Any byte can turn up in a program, line ends too.
    let bytes: Vec<u8> = (0..=255).chain(*b"\r\n\r\n").collect();
    // Windows doesn't allow quotes in a name.
    let program = if cfg!(windows) { "a b.PRG" } else { "a \"b\".PRG" };
    for name in [program, "a.sid", "a.d64"] { start(&u, &file(d.path(), name, &bytes)).unwrap() }
    u.insert(&file(d.path(), "side2.g64", &bytes)).unwrap();
    let want = ["POST runners:run_prg", "POST runners:sidplay", "run disk", "POST drives/a:mount?type=g64"];
    assert_eq!(m.did(), want.map(|w| (w.to_string(), bytes.clone())));
}

fn start(u: &Ultimate, file: &Path) -> Result<(), Trouble> { u.start(file, None, &|_| {}) }
const SETTINGS: &str = "POST configs";
fn setting(on: &str, size: &str) -> Vec<u8> { format!(r#"{{"C64 and Cartridge Settings":{{"RAM Expansion Unit":"{on}","REU Size":"{size}"}}}}"#).into_bytes() }

#[test]
fn a_disk_that_cannot_start_by_itself_is_put_in_and_then_loaded() {
    // Port 64 drops anything bigger without a word.
    for (name, size) in [("big.d64", 200_001), ("a.g64", 9), ("a.d71", 9), ("a.d81", 9)] {
        let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
        start(&Ultimate::new(m.address.clone()), &file(d.path(), name, &vec![7; size])).unwrap();
        assert_eq!(m.told(), [format!("POST drives/a:mount?type={}", &name[name.len() - 3..]), "POST runners:run_prg".into()]);
        assert_eq!(m.did()[0].1.len(), size);
    }
}

#[test]
fn a_memory_image_fills_the_expansion_before_the_program_starts() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
    let image = file(d.path(), "a.reu", &vec![7; 128 * 1024 + 5]);
    Ultimate::new(m.address.clone()).start(&file(d.path(), "a.prg", b"program"), Some(&image), &|_| {}).unwrap();
    // What was running could still use it, so that is stopped first.
    assert_eq!(m.told(), ["PUT machine:reboot", SETTINGS, "fill memory", "POST runners:run_prg"]);
    assert_eq!(m.did()[1].1, setting("Enabled", "256 KB"));
    // Whatever was in the rest is cleared.
    let memory = &m.did()[2].1;
    assert!(memory.len() == 256 * 1024 && memory[..128 * 1024 + 5].iter().all(|b| *b == 7) && memory[128 * 1024 + 5..].iter().all(|b| *b == 0));
}

#[test]
fn what_was_changed_for_a_program_is_put_back() {
    let d = tempfile::tempdir().unwrap();
    let (disk, image) = (file(d.path(), "a.d81", b"disk"), file(d.path(), "a.reu", b"memory"));
    let back = ["PUT drives/a:remove", "PUT drives/a:set_mode?mode=1541", SETTINGS];
    let m = Pretend::default().on();
    let u = Ultimate::new(m.address.clone());
    u.start(&disk, Some(&image), &|_| {}).unwrap();
    let before = m.told().len();
    u.stop().unwrap();
    assert_eq!(m.told()[before..], [&back[..], &["PUT machine:reboot"]].concat());
    assert_eq!(m.did()[before + 2].1, setting("Disabled", "2 MB"));
    // Once is enough: someone may have changed them since.
    u.stop().unwrap();
    assert_eq!(m.told().len(), before + 5);
    // It is also done if the program can't be started.
    let m = Pretend { refuses: "run_prg", ..Default::default() }.on();
    assert_eq!(Ultimate::new(m.address.clone()).start(&disk, Some(&image), &|_| {}), Err(Trouble::Refused));
    assert!(m.told().ends_with(&back.map(String::from)), "{:?}", m.told());
}

#[test]
fn what_could_not_be_put_back_is_put_back_later() {
    let (d, off) = (tempfile::tempdir().unwrap(), Arc::new(AtomicBool::new(false)));
    let m = Pretend { off: off.clone(), ..Default::default() }.on();
    let (disk, image) = (file(d.path(), "a.d81", b"disk"), file(d.path(), "a.reu", b"memory"));
    let lost_at_stop = || {
        let u = Ultimate::new(m.address.clone());
        u.start(&disk, Some(&image), &|_| {}).unwrap();
        off.store(true, SeqCst);
        assert!(u.stop().is_err());
        off.store(false, SeqCst);
        u
    };
    let back = ["PUT drives/a:remove", "PUT drives/a:set_mode?mode=1541", SETTINGS, "PUT machine:reboot"];
    lost_at_stop().stop().unwrap();
    assert!(m.told().ends_with(&back.map(String::from)), "{:?}", m.told());
    // Or once something else has been run, which changes nothing itself.
    let next = lost_at_stop().next();
    start(&next, &file(d.path(), "a.prg", b"program")).unwrap();
    next.stop().unwrap();
    assert!(m.told().ends_with(&back.map(String::from)), "{:?}", m.told());
}

/// The firmware makes it a 1541 for these, but leaves a 1571 alone.
#[test]
fn a_drive_that_was_a_1581_is_one_again_after_a_smaller_disk() {
    let d = tempfile::tempdir().unwrap();
    for name in ["a.d64", "a.g64"] {
        for (drive, back) in [(r#"{"enabled":true,"bus_id":8,"type":"1581"}"#, true), (r#"{"enabled":true,"bus_id":8,"type":"1571"}"#, false)] {
            let m = Pretend { drive, ..Default::default() }.on();
            let u = Ultimate::new(m.address.clone());
            start(&u, &file(d.path(), name, b"disk")).unwrap();
            u.stop().unwrap();
            assert_eq!(m.told().contains(&"PUT drives/a:set_mode?mode=1581".to_string()), back, "{name} {drive}");
        }
    }
}

#[test]
fn stopping_while_the_memory_fills_starts_nothing() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
    let u = Ultimate::new(m.address.clone());
    let image = file(d.path(), "a.reu", &vec![7; 1024 * 1024]);
    assert!(u.start(&file(d.path(), "a.prg", b"program"), Some(&image), &|percent| if percent >= 50 { u.give_up() }).is_err());
    u.stop().unwrap();
    assert!(!m.told().contains(&"POST runners:run_prg".to_string()) && m.told().last().unwrap() == "PUT machine:reboot");
}

/// Firmware before 3.15 can't be sent one, though it can use one.
#[test]
fn a_g64_that_older_firmware_refuses_says_so() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend { refuses: "type=g64", ..Default::default() }.on());
    let u = Ultimate::new(m.address.clone());
    assert_eq!(start(&u, &file(d.path(), "a.g64", b"disk")), Err(Trouble::Old));
    assert_eq!(u.insert(&file(d.path(), "side2.g64", b"disk")), Err(Trouble::Old));
}

/// It gives the same answer to a wrong password.
#[test]
fn a_disk_goes_in_once_the_last_one_has_been_written_to() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend { writing: Arc::new(2.into()), ..Default::default() }.on());
    Ultimate::new(m.address.clone()).insert(&file(d.path(), "side2.d64", b"disk")).unwrap();
    assert_eq!(m.told(), ["POST drives/a:mount?type=d64"]);
    let m = Pretend { writing: Arc::new(999.into()), ..Default::default() }.on();
    assert_eq!(Ultimate::new(m.address.clone()).insert(&file(d.path(), "side2.d64", b"disk")), Err(Trouble::Writing));
}

/// Sent while another was running, it left the screen black.
#[test]
fn the_last_cartridge_is_taken_out_before_another_goes_in() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
    start(&Ultimate::new(m.address.clone()), &file(d.path(), "a.crt", b"game")).unwrap();
    assert_eq!(m.did(), [("PUT machine:reboot".to_string(), vec![]), ("POST runners:run_crt".to_string(), b"game".to_vec())]);
}

#[test]
fn a_disk_is_sent_with_the_password() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend { password: "elite", ..Default::default() }.on());
    let disk = file(d.path(), "a.d64", b"disk");
    let u = Ultimate::new(m.address.clone());
    u.check(true).unwrap();
    start(&u, &disk).unwrap();
    assert_eq!(m.did(), [("run disk".to_string(), b"disk".to_vec())]);
    let wrong = Ultimate::new(Address { password: "lamer".into(), ..m.address.clone() });
    assert!(matches!(start(&wrong, &disk), Err(Trouble::Password)));
}

#[test]
fn silence_and_a_wrong_password_are_told_apart() {
    let m = Pretend { password: "elite", ..Default::default() }.on();
    assert!(matches!(Ultimate::new(Address { password: String::new(), ..m.address }).check(false), Err(Trouble::Password)));
    assert!(matches!(Ultimate::new(nobody()).check(false), Err(Trouble::Silent)));
}

#[test]
fn something_else_at_the_address_is_not_taken_for_an_ultimate() {
    let u = Ultimate::new(Pretend { refuses: "drives", ..Default::default() }.on().address);
    assert!(matches!(u.check(false), Err(Trouble::Stranger)));
}

#[test]
fn losing_touch_after_sending_is_told_apart_from_never_getting_through() {
    let d = tempfile::tempdir().unwrap();
    let files = [file(d.path(), "a.d64", b"disk"), file(d.path(), "a.prg", b"program")];
    let (lost, never) = (Ultimate::new(Pretend { dies: true, ..Default::default() }.on().address), Ultimate::new(nobody()));
    for f in &files {
        assert_eq!(start(&lost, f), Err(Trouble::Lost));
        assert!(matches!(start(&never, f), Err(Trouble::Silent | Trouble::Closed)));
    }
}

#[test]
fn a_disk_needs_drive_a_as_device_8() {
    for drive in [r#"{"enabled":false,"bus_id":8}"#, r#"{"enabled":true,"bus_id":9}"#] {
        let u = Ultimate::new(Pretend { drive, ..Default::default() }.on().address);
        assert!(matches!(u.check(true), Err(Trouble::Drive)));
        u.check(false).unwrap();
    }
}

#[test]
fn what_it_cannot_run_yet_is_known_beforehand() {
    let d = tempfile::tempdir().unwrap();
    let unfit = |name: &str, size: usize| unfit(&file(d.path(), name, &vec![0; size]));
    assert!(!unfit("a.prg", 9) && !unfit("a.crt", 9) && !unfit("a.sid", 9) && !unfit("a.D64", 196_608) && !unfit("a.d81", 9));
    assert!(unfit("a.tap", 9) && unfit("a.t64", 9));
}

#[test]
fn an_address_can_be_pasted_from_a_browser() {
    for typed in ["192.168.1.64", " http://192.168.1.64/ ", "HTTP://192.168.1.64"] { assert_eq!(Address::new(typed, "").unwrap().host, "192.168.1.64") }
    assert_eq!(Address::new("ultimate-64.local", "").unwrap().host, "ultimate-64.local");
    for bad in ["", "my ultimate", "a/b", "me@there"] { assert!(Address::new(bad, "").is_err(), "{bad}") }
}

#[test]
fn only_an_ultimate_is_found() {
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let to = s.local_addr().unwrap();
    thread::spawn(move || {
        let mut b = [0; 99];
        let (n, from) = s.recv_from(&mut b).unwrap();
        assert_eq!(&b[..n], b"jsondiskbox");
        for reply in ["hello", r#"{"product":"Printer"}"#, r#"{"product":"Ultimate 64","your_string":"diskbox"}"#] { s.send_to(reply.as_bytes(), from).unwrap(); }
    });
    assert_eq!(ask_around(to, Duration::from_millis(300)).unwrap(), [("127.0.0.1".to_string(), "Ultimate 64".to_string())]);
}

#[test]
fn one_lost_message_does_not_hide_an_ultimate() {
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let to = s.local_addr().unwrap();
    thread::spawn(move || {
        let mut b = [0; 99];
        s.recv_from(&mut b).unwrap();
        let (_, from) = s.recv_from(&mut b).unwrap();
        s.send_to(br#"{"product":"Ultimate 64","your_string":"diskbox"}"#, from).unwrap();
    });
    assert_eq!(ask_around(to, Duration::from_millis(1200)).unwrap().len(), 1);
}
