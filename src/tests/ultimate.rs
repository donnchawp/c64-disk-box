//! A pretend Ultimate 64, made from what the firmware's source does and what a real one was seen to do.
use crate::ultimate::*;
use std::{io::{BufRead, BufReader, Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc, Mutex}, thread, time::Duration};

type Said = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
#[derive(Clone)]
pub struct Pretend { pub password: &'static str, pub drive: &'static str, /** Answers commands with this starting like so with an error. */ pub refuses: &'static str, /** How long it thinks before each answer. */ pub slow: u64, /** Goes quiet once it has been sent something to run. */ pub dies: bool, /** Switched off for now. */ pub off: Arc<AtomicBool> }
impl Default for Pretend { fn default() -> Self { Pretend { password: "", drive: r#"{"enabled":true,"bus_id":8,"type":"1541"}"#, refuses: "none", slow: 0, dies: false, off: Arc::default() } } }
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
            let status = if password != self.password { "403 Forbidden" } else if what.contains("%3A") { "404 Not Found" } else if what.contains(self.refuses) { "415 Unsupported Media Type" } else { "200 OK" };
            // Real ones may list an error when all is well.
            let answer = format!(r#"{{"drives":[{{"a":{}}}],"errors":["OK"]}}"#, self.drive);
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
                0xff0b => said.lock().unwrap().push(("run disk".into(), data)),
                _ => {}
            }
        }
    }
}
/// What was uploaded, without the wrapping.
fn file_in(body: &[u8]) -> Vec<u8> {
    let find = |what: &[u8], from: usize| body[from..].windows(what.len()).position(|w| w == what).map(|p| p + from);
    let Some(start) = find(b"\r\n\r\n", 0) else { return vec![] };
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
    for name in ["a \"b\".PRG", "a.sid", "a.d64"] { u.start(&file(d.path(), name, &bytes)).unwrap() }
    u.insert(&file(d.path(), "side2.g64", &bytes)).unwrap();
    let want = ["POST runners:run_prg", "POST runners:sidplay", "run disk", "POST drives/a:mount?type=g64"];
    assert_eq!(m.did(), want.map(|w| (w.to_string(), bytes.clone())));
}

/// Sent while another was running, it left the screen black.
#[test]
fn the_last_cartridge_is_taken_out_before_another_goes_in() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend::default().on());
    Ultimate::new(m.address.clone()).start(&file(d.path(), "a.crt", b"game")).unwrap();
    assert_eq!(m.did(), [("PUT machine:reboot".to_string(), vec![]), ("POST runners:run_crt".to_string(), b"game".to_vec())]);
}

#[test]
fn a_disk_is_sent_with_the_password() {
    let (d, m) = (tempfile::tempdir().unwrap(), Pretend { password: "elite", ..Default::default() }.on());
    let disk = file(d.path(), "a.d64", b"disk");
    let u = Ultimate::new(m.address.clone());
    u.check(true).unwrap();
    u.start(&disk).unwrap();
    assert_eq!(m.did(), [("run disk".to_string(), b"disk".to_vec())]);
    let wrong = Ultimate::new(Address { password: "lamer".into(), ..m.address.clone() });
    assert!(matches!(wrong.start(&disk), Err(Trouble::Password)));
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
        assert_eq!(lost.start(f), Err(Trouble::Lost));
        assert!(matches!(never.start(f), Err(Trouble::Silent | Trouble::Closed)));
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
    assert!(!unfit("a.prg", 9) && !unfit("a.crt", 9) && !unfit("a.sid", 9) && !unfit("a.D64", 196_608));
    // Port 64 drops anything bigger without a word.
    assert!(unfit("big.d64", 200_001) && unfit("a.d81", 9) && unfit("a.tap", 9) && unfit("a.g64", 9));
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
